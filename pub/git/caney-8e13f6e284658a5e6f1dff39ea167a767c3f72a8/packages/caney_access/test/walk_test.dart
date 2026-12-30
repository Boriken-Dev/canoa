// The sign-in walked at random: a model of the flow over the backend and a stand-in host, in random orders of replies, losses,
// requests that never end, `onDone`s that fail and time passing. `--dart-define=WALKS=20000` walks longer.
import 'dart:async';
import 'dart:math';

import 'package:caney/sign_in.dart';
import 'package:caney_access/caney_access.dart';
import 'package:fake_async/fake_async.dart';
import 'package:flutter/foundation.dart';
import 'package:flutter_test/flutter_test.dart';

import 'host.dart' show address, done, more, refused;

const _walks = int.fromEnvironment('WALKS', defaultValue: 300);

/// A request as the browser sends it, with the cookies it had then.
class _Request {
  _Request(this.request, this.pending, this.session);
  final SignInRequest request;
  final int? pending, session;
  final answer = Completer<Object?>();
  bool processed = false,
      over = false,
      never = false,
      givenUp = false,
      aged = false;
  Object? reply;
  void Function()? cookies;

  /// The flow that made it, and what the flow was at.
  final _Flow? flow = Zone.current[#flow] as _Flow?;
  final int? epoch = Zone.current[#epoch] as int?;
  bool get waitedFor =>
      !givenUp && flow != null && flow!.live && flow!.epoch == epoch;
}

/// What `SignInFlow` does with a backend, as far as the walk needs it.
class _Flow {
  _Flow(this.number);
  final int number;
  String state = 'loading';
  bool live = true, timed = false;
  int epoch = 0;
  final out = <Object>{};

  /// Whose password it took last.
  String? who;

  /// Who was signed in when it last said so.
  String? said;

  @override
  String toString() => 'flow $number ($state)';
}

class _Walk {
  _Walk(
    int seed, {
    required this.cookie,
    required this.honours,
    required this.fails,
  }) : random = Random(seed) {
    backend = AccessSignIn(address: address, send: send, onDone: onDone);
  }

  final Random random;

  /// The host keeps the session in a cookie, the app's send aborts what is given up, and things fail.
  final bool cookie, honours, fails;
  late final AccessSignIn backend;

  final trace = <String>[];
  final broken = <String>{};
  final requests = <_Request>[];
  final keeps = <(Map<Object?, Object?>, Completer<void>)>[];
  final sessions = <int, String>{}, pendings = <int, String>{};
  final flows = <_Flow>[];
  final announced = <String>{};
  int? jarSession, jarPending;
  Map<Object?, Object?>? held;
  _Flow? newest, lastSaid;
  int ids = 0, people = 0;

  /// How many requests had been made when the cookie of a sign-in already given up was set all the same, which only a
  /// send that ignores `givenUp` lets happen. No client can stop that cookie: it can only answer it with `start_again`.
  int? stray;

  void flag(String rule) {
    if (broken.add(rule)) trace.add('!!! $rule');
  }

  Future<Object?> send(SignInRequest request, Future<void> givenUp) {
    final sent = _Request(request, jarPending, jarSession)
      ..never = random.nextInt(12) == 0;
    requests.add(sent);
    trace.add(
      '  #${requests.length} ${request.call}${sent.never ? ' (never)' : ''}',
    );
    unawaited(
      givenUp.then((_) {
        sent.givenUp = true;
        if (!honours || sent.over) return;
        sent.over = true;
        sent.answer.completeError(StateError('aborted'));
      }),
    );
    return sent.answer.future;
  }

  Future<void> onDone(Object? data) async {
    final given = data! as Map<Object?, Object?>;
    final who = given['who']! as String;
    if (given['by'] case final _Request by) {
      if (by.flow != null && !by.waitedFor) {
        flag('onDone got a sign-in nobody waits for');
      }
    } else if (!announced.contains(who) &&
        held?['who'] != who &&
        !flows.any((f) => f.live && f.who == who)) {
      flag('a first question signed in somebody who gave up');
    }
    final end = Completer<void>();
    keeps.add((given, end));
    trace.add('  onDone($who)');
    await end.future;
    held = given;
    trace.add('  kept $who');
  }

  void process(_Request sent) {
    sent.processed = true;
    final call = sent.request.call;
    trace.add('host does #${requests.indexOf(sent) + 1} $call');
    final pending = cookie
        ? sent.pending
        : int.tryParse('${sent.request.body['token']}');
    void signIn(String who) {
      final id = ++ids;
      sessions[id] = who;
      sent.reply = done({'who': who, 'id': id, 'by': sent});
      sent.cookies = () {
        jarSession = id;
        jarPending = null;
      };
    }

    switch (call) {
      case SignInCall.offer:
        final session = cookie ? sent.session : held?['id'] as int?;
        sent.reply = switch (sessions[session]) {
          final who? => done({'who': who, 'id': session}),
          null when pendings.containsKey(pending) => more(['totp'], next: true),
          null => more(['password']),
        };
      case SignInCall.password when random.nextInt(8) == 0:
        sent.reply = refused('failed');
      case SignInCall.password when random.nextBool():
        final id = ++ids;
        pendings[id] = sent.request.body['name']! as String;
        sent.reply = more(['totp'], next: true, token: cookie ? null : '$id');
        sent.cookies = () => jarPending = id;
      case SignInCall.password:
        signIn(sent.request.body['name']! as String);
      case SignInCall.code:
        final who = pendings.remove(pending);
        if (who == null) {
          sent.reply = refused('ended', ended: true);
          sent.cookies = () => jarPending = null;
        } else {
          signIn(who);
        }
      case SignInCall.startAgain:
        pendings.remove(pending);
        if (cookie && sessions.remove(sent.session) != null) {
          if (held?['id'] == sent.session) {
            flag('start_again ended the session the app holds');
          }
        }
        sent.cookies = () => jarPending = jarSession = null;
    }
  }

  // The flow.

  int supersede(_Flow flow) {
    if (flow.out.isNotEmpty) backend.abandon();
    flow.out.clear();
    return ++flow.epoch;
  }

  void serve(_Flow flow) {
    final before = newest;
    newest = flow;
    if (before == null || before == flow || before.state == 'signed') return;
    supersede(before);
    before.state = 'ended';
  }

  Future<T> ask<T>(_Flow flow, Future<T> Function() call) async {
    final mine = Object();
    flow.out.add(mine);
    try {
      return await runZoned(
        call,
        zoneValues: {#flow: flow, #epoch: flow.epoch},
      );
    } finally {
      flow.out.remove(mine);
    }
  }

  void announce(_Flow flow, String? own) {
    final who = held?['who'] as String?;
    trace.add('  $flow says signed in; the app holds $who');
    if (own != null && own != who) {
      flag('a screen signed in another than typed');
    }
    flow.said = who;
    if (who != null) announced.add(who);
    lastSaid = flow;
  }

  Future<void> fetch(_Flow flow, int epoch) async {
    try {
      final offer = await ask(flow, backend.offer);
      if (!flow.live || epoch != flow.epoch) return;
      if (offer == null) {
        flow.state = 'signed';
        announce(flow, null);
      } else {
        flow.state = offer.next ? 'code' : 'first';
        flow.who = null;
      }
    } on Object {
      if (flow.live && epoch == flow.epoch) flow.state = 'panel';
    }
  }

  void restart(_Flow flow) {
    final epoch = supersede(flow);
    flow
      ..state = 'loading'
      ..timed = false;
    unawaited(fetch(flow, epoch));
  }

  Future<void> step(_Flow flow, Future<SignInAnswer> Function() call) async {
    final epoch = flow.epoch, was = flow.state;
    flow
      ..timed = was == 'code'
      ..state = 'busy';
    try {
      final answer = await ask(flow, call);
      if (!flow.live || epoch != flow.epoch) return;
      switch (answer) {
        case SignInDone():
          flow.state = 'signed';
          announce(flow, flow.who);
        case SignInMore():
          flow.state = 'code';
        case SignInDenied(ended: true):
          restart(flow);
        case SignInDenied() || SignInHeld():
          flow.state = was;
      }
    } on Object {
      if (flow.live && epoch == flow.epoch) flow.state = was;
    }
  }

  Future<void> startAgain(_Flow flow) async {
    final epoch = supersede(flow);
    flow.state = 'loading';
    try {
      await ask(flow, backend.startAgain);
    } on Object {
      if (flow.live && epoch == flow.epoch) flow.state = 'panel';
      return;
    }
    if (flow.live && epoch == flow.epoch) await fetch(flow, epoch);
  }

  // The walk.

  List<(String, void Function())> moves(
    FakeAsync async, {
    required bool draining,
  }) {
    final live = [...flows.where((f) => f.live)];
    final idle =
        requests.every((r) => r.over || r.never) &&
        keeps.every((k) => k.$2.isCompleted);
    return [
      for (final sent in requests)
        if (!sent.never && !sent.processed) ('', () => process(sent)),
      for (final sent in requests)
        if (sent.processed && !sent.over)
          (
            'reply of #${requests.indexOf(sent) + 1} arrives',
            () {
              sent.over = true;
              final before = jarSession;
              if (cookie) sent.cookies?.call();
              if (jarSession != before) {
                final late_ =
                    sent.givenUp && sent.request.call != SignInCall.startAgain;
                stray = late_ && jarSession != null ? requests.length : null;
              }
              sent.answer.complete(sent.reply);
            },
          ),
      for (final sent in requests)
        if (fails && !draining && !sent.over && random.nextInt(6) == 0)
          (
            '#${requests.indexOf(sent) + 1} is lost',
            () {
              sent.over = true;
              sent.answer.completeError(StateError('net'));
            },
          ),
      for (final (data, end) in keeps)
        if (!end.isCompleted) ...[
          ('onDone ends', end.complete),
          if (fails && !draining && random.nextInt(3) == 0)
            (
              'onDone of ${data['who']} throws',
              () => end.completeError(StateError('disk')),
            ),
        ],
      // The backend waits its time limit even for a request it gave up.
      if (requests.any((r) => !r.over && !r.aged) &&
          (draining || random.nextInt(4) == 0))
        (
          'time passes',
          () {
            for (final sent in requests) {
              sent.aged = true;
            }
            async.elapse(const Duration(seconds: 31));
          },
        ),
      if (!draining) ...[
        if (newest == null || !newest!.live || random.nextInt(6) == 0)
          (
            'a flow begins',
            () {
              final flow = _Flow(flows.length);
              flows.add(flow);
              serve(flow);
              unawaited(fetch(flow, ++flow.epoch));
            },
          ),
        for (final flow in live) ...[
          if (random.nextInt(5) == 0)
            (
              '$flow goes',
              () {
                supersede(flow);
                flow.live = false;
              },
            ),
          if (flow.state == 'first')
            (
              '$flow takes a password',
              () {
                final who = flow.who = 'p${people++}';
                unawaited(step(flow, () => backend.password(who, 'x')));
              },
            ),
          if (flow.state == 'code') ...[
            (
              '$flow takes a code',
              () => unawaited(
                step(flow, () => backend.code('1', recovery: false)),
              ),
            ),
            ('$flow starts again', () => unawaited(startAgain(flow))),
          ],
          if (flow.state == 'ended')
            (
              '$flow starts again',
              () {
                serve(flow);
                unawaited(startAgain(flow));
              },
            ),
          if (flow.state == 'panel') ('$flow retries', () => restart(flow)),
          if (flow.state == 'busy' && flow.timed && flow.out.isNotEmpty)
            ('$flow: time up', () => restart(flow)),
        ],
        if (live.isEmpty && held != null && idle)
          (
            'signs out',
            () {
              sessions.remove(held!['id']);
              jarSession = null;
              held = null;
              lastSaid = null;
              stray = null;
            },
          ),
      ],
    ];
  }

  bool move(FakeAsync async, {required bool draining}) {
    final all = moves(async, draining: draining);
    if (all.isEmpty) return false;
    final (name, act) = all[random.nextInt(all.length)];
    if (name.isNotEmpty) trace.add(name);
    act();
    async.flushMicrotasks();
    final said = lastSaid;
    if (said != null &&
        said.live &&
        said.state == 'signed' &&
        held?['who'] != said.said) {
      flag('the app holds another than the screen said');
    }
    if (requests
            .where(
              (r) =>
                  !r.over &&
                  r.waitedFor &&
                  r.request.call != SignInCall.startAgain,
            )
            .length >
        1) {
      flag('two requests are waited for at once');
    }
    return true;
  }

  void run(FakeAsync async, int steps) {
    for (var i = 0; i < steps; i++) {
      move(async, draining: false);
    }
    for (var i = 0; i < 300; i++) {
      if (!move(async, draining: true)) break;
    }
    if (flows.any((f) => f.live && {'busy', 'loading'}.contains(f.state))) {
      flag('a screen is busy for ever');
    }
    if (stray case final after?) {
      // One that was under way may have failed: what is owed goes before the next question.
      async.elapse(const Duration(seconds: 31));
      backend.offer().ignore();
      async.elapse(const Duration(seconds: 31));
      if (requests
          .skip(after)
          .every((r) => r.request.call != SignInCall.startAgain)) {
        flag('a late sign-in was not answered with start_again');
      }
    }
    if (cookie && held != null && stray == null) {
      final named = sessions[jarSession];
      if (named != null && named != held!['who']) {
        flag('the browser names another than the app holds');
      }
    }
  }
}

void main() {
  test('nobody is signed in as another, and no screen says what is not so', () {
    final print_ = debugPrint;
    debugPrint = (_, {wrapWidth}) {};
    addTearDown(() => debugPrint = print_);
    final found = <String>[];
    for (var setting = 0; setting < 8; setting++) {
      final cookie = setting & 4 == 0;
      final honours = setting & 2 == 0;
      final fails = setting & 1 == 1;
      final counts = <String, int>{};
      final shortest = <String, List<String>>{};
      for (var seed = 0; seed < _walks; seed++) {
        fakeAsync((async) {
          final walk = _Walk(
            seed,
            cookie: cookie,
            honours: honours,
            fails: fails,
          )..run(async, 8 + seed % 30);
          for (final rule in walk.broken) {
            counts[rule] = (counts[rule] ?? 0) + 1;
            if (walk.trace.length < (shortest[rule]?.length ?? 1 << 30)) {
              shortest[rule] = walk.trace;
            }
          }
        });
      }
      for (final MapEntry(key: rule, value: count) in counts.entries) {
        found.add(
          'cookie=$cookie honours=$honours fails=$fails: $rule ($count of '
          '$_walks)\n    ${shortest[rule]!.join('\n    ')}',
        );
      }
    }
    expect(found.join('\n'), isEmpty);
  }, timeout: const Timeout.factor(_walks / 300));
}
