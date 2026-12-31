// The sign-in walked at random: a model of the flow over the backend and a stand-in host, in random orders of replies, losses
// (some after the cookie came), requests that never end, refusals of the app's own and of an end by the host, `onDone`s that
// fail and time passing. The app's send signs some in by itself and asks again after one refusal. Each rule it flags is
// looked at as early as the model can tell, since few walks reach the end with the fault still to be seen.
// `--dart-define=WALKS=20000` walks longer.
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
  _Request(this.request, this.pending, this.session, {required this.own});
  final SignInRequest request;
  final int? pending, session;

  /// The app checks this one itself: the host never sees it.
  final bool own;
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

  /// The app refused the reply of the call it waits for.
  bool refused = false;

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

  /// How many requests had been made when the app refused one that can sign in: an end is to follow.
  int? refusedAt;

  /// The app refused a request long after it was given up, which its page forbids: what is told then may end a later
  /// session.
  bool refusedLate = false;

  /// The last end of a sign-in that was answered did not get through.
  bool unended = false;

  void flag(String rule) {
    if (broken.add(rule)) trace.add('!!! $rule');
  }

  /// The app's send: one request, or a second after a refusal it can mend.
  Future<Object?> send(SignInRequest request, Future<void> givenUp) async {
    var gone = false;
    unawaited(givenUp.then((_) => gone = true));
    final reply = await post(request, givenUp);
    if (reply case {'kind': 'refused', 'reason': 'mend'} when !gone) {
      return post(request, givenUp);
    }
    return reply;
  }

  Future<Object?> post(SignInRequest request, Future<void> givenUp) {
    final own = request.call == SignInCall.password && random.nextInt(4) == 0;
    if (unended && request.call != SignInCall.startAgain) {
      flag('something was asked before an owed end got through');
    }
    final sent = _Request(request, jarPending, jarSession, own: own)
      ..never = random.nextInt(12) == 0;
    if (request.call != SignInCall.startAgain &&
        sent.flow != null &&
        !sent.waitedFor) {
      flag('something was asked for a sign-in nobody waits for');
    }
    requests.add(sent);
    trace.add(
      '  #${requests.length} ${request.call}${own ? ' (the app\'s own)' : ''}'
      '${sent.never ? ' (never)' : ''}',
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
      } else {
        // It takes the place of what an earlier screen said.
        lastSaid = null;
      }
      // The app's own sets no cookie, so none of another may stand as it is kept.
      final named = sessions[jarSession];
      if (cookie && stray == null && named != null && named != who) {
        flag('a sign-in of the app\'s own was kept beside another\'s cookie');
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

  /// [mayRefuse]: the host may refuse to end a sign-in.
  void process(_Request sent, {required bool mayRefuse}) {
    sent.processed = true;
    final call = sent.request.call;
    if (sent.own) {
      trace.add('the app checks #${requests.indexOf(sent) + 1}');
      final who = sent.request.body['name']! as String;
      sent.reply = AccessAppDone({'who': who, 'by': sent});
      return;
    }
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
        sent.reply = refused(random.nextBool() ? 'failed' : 'mend');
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
      case SignInCall.startAgain when mayRefuse && random.nextInt(5) == 0:
        sent.reply = refused('unavailable');
      case SignInCall.startAgain:
        pendings.remove(pending);
        if (cookie && sessions.remove(sent.session) != null) {
          if (held?['id'] == sent.session && !refusedLate) {
            flag('start_again ended the session the app holds');
          }
          refusedLate = false;
        }
        sent.cookies = () => jarPending = jarSession = null;
    }
  }

  /// The reply reaches the browser, its cookies with it.
  void arrive(_Request sent) {
    sent.over = true;
    // A host's sign-in that is waited for takes the place of whatever was to be ended.
    if (sent.reply case {'kind': 'done'} when !sent.givenUp) refusedAt = null;
    final before = jarSession;
    if (cookie) sent.cookies?.call();
    if (jarSession != before) {
      final late_ = sent.givenUp && sent.request.call != SignInCall.startAgain;
      stray = late_ && jarSession != null ? requests.length : null;
    }
  }

  // The flow.

  int supersede(_Flow flow) {
    flow.refused = false;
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
      answered(flow, offer);
      if (offer == null) {
        flow.state = 'signed';
        announce(flow, null);
      } else {
        flow.state = offer.next ? 'code' : 'first';
        flow.who = null;
      }
    } on Object catch (error) {
      if (flow.live && epoch == flow.epoch) {
        answered(flow, error);
        flow.state = 'panel';
      }
    }
  }

  /// How an end of a sign-in was answered, while the backend still waited.
  void ended(_Request sent, {required bool through}) {
    if (sent.request.call == SignInCall.startAgain && !sent.aged) {
      unended = !through;
    }
  }

  /// What the app refused is what the screen is told, and whose password it was is nobody's to sign in.
  void answered(_Flow flow, Object? answer) {
    if (flow.refused && !(answer is SignInDenied && answer.reason == 'older')) {
      flag('the app\'s refusal was not the answer');
    }
    if (flow.refused) flow.who = null;
    flow.refused = false;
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
      answered(flow, answer);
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
        if (!sent.never && !sent.processed)
          ('', () => process(sent, mayRefuse: fails && !draining)),
      for (final sent in requests)
        if (sent.processed && !sent.over)
          (
            'reply of #${requests.indexOf(sent) + 1} arrives',
            () {
              // What the app checked and answers too late owes the host nothing.
              final late_ = sent.own && sent.aged;
              final before = requests.length;
              final reply = sent.reply;
              ended(sent, through: reply is! Map || reply['kind'] != 'refused');
              arrive(sent);
              sent.answer.complete(sent.reply);
              async.flushMicrotasks();
              if (late_ &&
                  requests
                      .skip(before)
                      .any((r) => r.request.call == SignInCall.startAgain)) {
                flag(
                  'a late sign-in of the app\'s own was answered with start_again',
                );
              }
            },
          ),
      for (final sent in requests)
        // More often for one given up: what comes late is what is seldom met.
        if (fails &&
            (!draining || sent.givenUp) &&
            sent.processed &&
            !sent.over &&
            random.nextInt(sent.givenUp ? 2 : 4) == 0)
          (
            'the app refuses the reply of #${requests.indexOf(sent) + 1}',
            () {
              ended(sent, through: false);
              arrive(sent);
              if (sent.givenUp && sent.aged) refusedLate = true;
              if (!{
                SignInCall.offer,
                SignInCall.startAgain,
              }.contains(sent.request.call)) {
                refusedAt = requests.length;
              }
              if (sent.waitedFor &&
                  sent.request.call != SignInCall.startAgain) {
                sent.flow!.refused = true;
              }
              const older = SignInDenied('older');
              random.nextBool()
                  ? sent.answer.completeError(older)
                  : sent.answer.complete(older);
            },
          ),
      for (final sent in requests)
        if (fails && !draining && !sent.over && random.nextInt(4) == 0)
          (
            '#${requests.indexOf(sent) + 1} is lost',
            () {
              ended(sent, through: false);
              sent.over = true;
              sent.answer.completeError(StateError('net'));
            },
          ),
      // The head of a reply, the cookie with it, and no body. One lost so after the backend stopped waiting for it is
      // beyond any client.
      for (final sent in requests)
        if (cookie &&
            fails &&
            !draining &&
            sent.cookies != null &&
            !sent.over &&
            !sent.aged &&
            random.nextBool())
          (
            '#${requests.indexOf(sent) + 1} brings its cookie and no body',
            () {
              ended(sent, through: false);
              arrive(sent);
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
          if (random.nextInt(12) == 0)
            (
              '$flow goes',
              () {
                supersede(flow);
                flow.live = false;
              },
            ),
          // Twice: what a password leaves behind is met by the next one.
          if (flow.state == 'first')
            ...List.filled(2, (
              '$flow takes a password',
              () {
                final who = flow.who = 'p${people++}';
                unawaited(step(flow, () => backend.password(who, 'x')));
              },
            )),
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
    for (final (after, rule) in [
      if (stray != null) (stray!, 'a late sign-in was not answered'),
      if (refusedAt != null) (refusedAt!, 'a refused step was not answered'),
    ]) {
      // One that was under way may have failed: what is owed goes before the next question.
      async.elapse(const Duration(seconds: 31));
      backend.offer().ignore();
      async.elapse(const Duration(seconds: 31));
      if (requests
          .skip(after)
          .every((r) => r.request.call != SignInCall.startAgain)) {
        flag('$rule with start_again');
      }
    }
    final named = sessions[jarSession];
    if (cookie &&
        stray == null &&
        held != null &&
        named != null &&
        named != held!['who']) {
      // What a step with no reply may have left is ended before the next first question, and not sooner.
      async.elapse(const Duration(seconds: 31));
      final before = requests.length;
      backend.offer().ignore();
      async.elapse(const Duration(seconds: 31));
      if (requests.skip(before).firstOrNull?.request.call !=
          SignInCall.startAgain) {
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
          )..run(async, 10 + seed % 50);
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
