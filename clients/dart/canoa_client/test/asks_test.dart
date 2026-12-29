import 'package:canoa_client/asks/ask.dart';
import 'package:canoa_client/asks/asks_host.dart';
import 'package:canoa_client/asks/asks_model.dart';
import 'package:canoa_client/control/control_client.dart';
import 'package:test/test.dart';

import 'asks_fake.dart';

/// [AsksHost] that refuses the list while [refused] says so.
final class _Refusing implements AsksHost {
  _Refusing(this._host, this.refused);

  final AsksHost _host;
  final bool Function() refused;

  @override
  Future<AskList> list() => refused() ? Future.error(const ControlFailed(-32001, 'the key holds no grant for this')) : _host.list();

  @override
  Future<void> subscribe() => _host.subscribe();

  @override
  Stream<AskChange> get changes => _host.changes;

  @override
  Stream<void> get reconnected => _host.reconnected;

  @override
  void dispose() => _host.dispose();

  @override
  dynamic noSuchMethod(Invocation invocation) => super.noSuchMethod(invocation);
}

Future<void> settle() => Future<void>.delayed(const Duration(milliseconds: 20));

Future<AsksModel> window(FakeAsks host, {DateTime Function()? now}) async {
  final model = AsksModel(host.host(), now: now);
  addTearDown(model.dispose);
  await model.start();
  return model;
}

List<String> methods(FakeAsks host) => [for (final (method, _) in host.calls) method];
List<Object?> last(FakeAsks host) => [host.calls.last.$1, host.calls.last.$2];

void main() {
  test('an ask is read with everything the wire says of it', () {
    final ask = Ask.parse({
      ...wireAsk('a7', state: 'answered', revision: 4),
      'multiple': true,
      'kind': 'todo',
      'meanwhile': 'SQLite for now.',
      'needed_by': 'the release',
      'references': ['docs/store.md:3', 'https://example.org/a'],
      'later_until_ms': null,
      'answer': {'at_ms': 1500, 'choices': ['2'], 'text': 'for the portal'},
      'thread': [
        {'at_ms': 1600, 'by': 'agent', 'text': 'Which version?'},
      ],
      'agent': 'Claude',
      'waiting': true,
      'delivery': 'not_confirmed',
      'held': 'the conversation is closed',
      'held_code': 'no_agent',
    })!;

    expect((ask.id, ask.kind, ask.state, ask.revision, ask.multiple), ('a7', AskKind.todo, AskState.answered, 4, true));
    expect((ask.meanwhile, ask.neededBy, ask.agent), ('SQLite for now.', 'the release', 'Claude'));
    expect(ask.references, ['docs/store.md:3', 'https://example.org/a']);
    expect((ask.delivery, ask.waiting, ask.hold), (AskDelivery.notConfirmed, true, AskHold.noAgent));
    expect(ask.picked.map((c) => c.label), ['PostgreSQL']);
    expect(ask.thread.single.by, AskAuthor.agent);
    expect(ask.group, AskGroup.answered);
    expect(Ask.parse({...wireAsk('a7'), 'state': 'something_new'}), isNull);
  });

  test('reads the asks, watches for changes and follows the pushes', () async {
    final host = FakeAsks()..add(wireAsk('a1'));
    final model = await window(host);

    expect(model.asks.map((a) => a.id), ['a1']);
    expect(host.calls.first.$1, 'asks/watch');
    // The `asks` methods refuse a member they do not know.
    expect([host.calls[1].$1, host.calls[1].$2], ['asks/list', const <String, Object?>{}]);

    host.add(wireAsk('a2', title: 'Sign the release', at: 1100));
    host.change('a2', const {});
    await settle();
    expect(model.asks.map((a) => a.id), ['a2', 'a1']);
    expect(model.dueCount(), 2);
    expect(model.dueCount('s1'), 2);
    expect(model.dueCount('another'), 0);
  });

  test('a host without the asks service is told apart from one that could not be read', () async {
    final host = FakeAsks()..service = false;
    final without = await window(host);
    expect(without.offered, isFalse);
    final with_ = await window(FakeAsks());
    expect(with_.offered, isTrue);
    // The host is started anew with the service, and a read finds it.
    host.service = true;
    await without.refresh();
    expect(without.offered, isTrue);
    expect(without.error, isNull);
  });

  test('a push of a revision already held reads nothing', () async {
    final host = FakeAsks()..add(wireAsk('a1'));
    final model = await window(host);
    model.pick('a1', '2');
    await model.answer('a1');
    await settle();
    expect(methods(host), isNot(contains('asks/read')));
  });

  test('answering sends the choices and the words, and the draft goes', () async {
    final host = FakeAsks()..add(wireAsk('a1'));
    final model = await window(host);
    model
      ..pick('a1', '1')
      ..pick('a1', '2')
      ..write('a1', 'for the portal');

    expect(await model.answer('a1'), isTrue);

    expect(last(host), ['asks/answer', {'id': 'a1', 'revision': 1, 'choices': ['2'], 'text': 'for the portal'}]);
    expect(model['a1']!.state, AskState.answered);
    expect(model.draft('a1').empty, isTrue);
  });

  test('two windows answering at once give one answer', () async {
    final host = FakeAsks()..add(wireAsk('a1'));
    final first = await window(host);
    final second = await window(host);
    // The second window has not heard of the first's answer when it sends its own.
    host.holdPushes = true;
    first.pick('a1', '1');
    second.pick('a1', '2');

    final both = await Future.wait([first.answer('a1'), second.answer('a1')]);

    expect(both, [true, false]);
    expect((host.asks['a1']!['answer'] as Map)['choices'], ['1']);
    expect(second.problem('a1')!.moved, isTrue);
    expect(second['a1']!.answer!.choices, ['1'], reason: 'the refused window reads the ask again');
    expect(second.draft('a1').choices, {'2'}, reason: 'what was picked is not thrown away');
    expect(methods(host).where((m) => m == 'asks/answer'), hasLength(2));
  });

  test('an answer given elsewhere while the person writes is not written over', () async {
    final host = FakeAsks()..add(wireAsk('a1'));
    final first = await window(host);
    final second = await window(host);
    second.write('a1', 'mine');
    first.pick('a1', '1');
    await first.answer('a1');
    await settle();
    host.calls.clear();

    expect(await second.answer('a1'), isFalse);

    expect(methods(host), isEmpty, reason: 'nothing is sent over an answer not seen');
    expect(second.problem('a1')!.moved, isTrue);
    expect(second.draft('a1').editing, isTrue, reason: 'the words stay in sight beside the answer that stands');
    expect(second.draft('a1').text, 'mine');
    // Told once, the person may still send it.
    expect(await second.answer('a1'), isTrue);
    expect((host.asks['a1']!['answer'] as Map)['text'], 'mine');
  });

  test('choices the agent changes drop what was picked and keep what was written', () async {
    final host = FakeAsks()..add(wireAsk('a1'));
    final model = await window(host);
    model
      ..pick('a1', '2')
      ..write('a1', 'and why');

    host.change('a1', {
      'choices': [
        {'id': '1', 'label': 'MySQL', 'recommended': false},
        {'id': '2', 'label': 'SQLite', 'recommended': false},
      ],
    });
    await settle();

    expect(model.draft('a1').choices, isEmpty);
    expect(model.draft('a1').choicesChanged, isTrue);
    expect(model.draft('a1').text, 'and why');
    expect(await model.answer('a1'), isFalse, reason: 'the person has not seen the new ask answered yet');
    expect(methods(host), isNot(contains('asks/answer')));
  });

  test('changing an answer opens the form with it', () async {
    final host = FakeAsks()..add(wireAsk('a1'));
    final model = await window(host);
    model.pick('a1', '1');
    await model.answer('a1');

    model.change('a1');
    expect(model.draft('a1').editing, isTrue);
    expect(model.draft('a1').choices, {'1'});
    model.pick('a1', '2');
    expect(await model.answer('a1'), isTrue);
    expect(model['a1']!.answer!.choices, ['2']);
  });

  test('ask back, decide yourself, reopen and send again say what they are', () async {
    final host = FakeAsks()..add(wireAsk('a1'));
    final model = await window(host);

    model.write('a1', 'Which version?');
    expect(await model.askBack('a1'), isTrue);
    expect(last(host), ['asks/reply', {'id': 'a1', 'revision': 1, 'text': 'Which version?'}]);

    expect(await model.decideYourself('a1'), isTrue);
    expect(last(host), ['asks/dismiss', {'id': 'a1', 'revision': 2}]);

    expect(await model.reopen('a1'), isTrue);
    expect(last(host), ['asks/reopen', {'id': 'a1', 'revision': 3}]);

    expect(await model.sendAgain('a1'), isTrue);
    expect(last(host), ['asks/send_again', {'id': 'a1', 'revision': 4}]);
  });

  test('a second press sends nothing while the first is on its way', () async {
    final host = FakeAsks()..add(wireAsk('a1'));
    final model = await window(host);
    model.pick('a1', '1');

    final both = await Future.wait([model.answer('a1'), model.answer('a1')]);

    expect(both, [true, false]);
    expect(methods(host).where((m) => m == 'asks/answer'), hasLength(1));
  });

  test('continue now waits, and says so', () async {
    final host = FakeAsks()..add(wireAsk('a1', state: 'answered'));
    final model = await window(host);

    final running = model.continueNow('a1');
    expect(model.continuing('a1'), isTrue);
    expect(await running, isTrue);
    expect(model.continuing('a1'), isFalse);
    expect(model['a1']!.delivery, AskDelivery.given);
    final sent = host.calls.where((call) => call.$1 == 'asks/continue').single;
    expect(sent.$2, {'id': 'a1'});
  });

  test('an ask put off is not due until its time, and comes last', () async {
    var now = DateTime.fromMillisecondsSinceEpoch(5000);
    final host = FakeAsks()
      ..add(wireAsk('a1', at: 2000))
      ..add(wireAsk('a2', at: 1000));
    final model = await window(host, now: () => now);

    await model.later('a1', DateTime.fromMillisecondsSinceEpoch(5050));

    expect(model.dueCount(), 1);
    expect(model.shown(AskGroup.open).map((a) => a.id), ['a2', 'a1']);
    var told = 0;
    model.addListener(() => told++);
    now = DateTime.fromMillisecondsSinceEpoch(6000);
    await Future<void>.delayed(const Duration(milliseconds: 120));
    expect(told, greaterThan(0), reason: 'the views are told when the time passes');
    expect(model.dueCount(), 2);
  });

  test('a list is narrowed by group, workspace and session', () async {
    final host = FakeAsks()
      ..add(wireAsk('a1'))
      ..add(wireAsk('a2', state: 'answered', workspace: 'c:/work/other', session: 's2'))
      ..add(wireAsk('a3', state: 'delivered'))
      ..add(wireAsk('a4', state: 'withdrawn'))
      ..add(wireAsk('a5', state: 'dismissed', workspace: ''));
    final model = await window(host);

    expect(model.shown(AskGroup.open).map((a) => a.id), ['a1']);
    expect(model.shown(AskGroup.answered).map((a) => a.id), ['a2']);
    expect(model.shown(AskGroup.settled).map((a) => a.id).toSet(), {'a3', 'a4', 'a5'});
    expect(model.shown(AskGroup.answered, workspace: 'c:/work/shop'), isEmpty);
    expect(model.shown(AskGroup.answered, session: 's2').map((a) => a.id), ['a2']);
    expect(model.workspaces, ['c:/work/other', 'c:/work/shop']);
    expect(model.has('s2'), isTrue);
  });

  test('a link made again subscribes and reads again', () async {
    final host = FakeAsks()..add(wireAsk('a1'));
    final model = await window(host);
    host.calls.clear();

    // The host's side ends the link; what changed meanwhile was pushed to nobody.
    final gone = host.links.single;
    await gone.close();
    host.add(wireAsk('a2', at: 3000));
    await Future<void>.delayed(const Duration(seconds: 1));

    expect(methods(host), containsAll(['asks/watch', 'asks/list']));
    expect(model.asks.map((a) => a.id), ['a2', 'a1']);
  });

  test('a window told it missed pushes reads the list again', () async {
    final host = FakeAsks()..add(wireAsk('a1'));
    final model = await window(host);

    host.add(wireAsk('a2', at: 3000));
    host.miss();
    await settle();

    expect(model.asks.map((a) => a.id), ['a2', 'a1']);
  });

  test('opening an ask reads the follow-ups a list leaves out, once', () async {
    final host = FakeAsks()
      ..add({
        ...wireAsk('a1'),
        'thread': [
          {'at_ms': 1600, 'by': 'person', 'text': 'Which version?'},
          {'at_ms': 1700, 'by': 'agent', 'text': 'The third.'},
        ],
      })
      ..add(wireAsk('a2', at: 900));
    final model = await window(host);
    expect(model['a1']!.threadCount, 2);
    expect(model['a1']!.thread, isEmpty);
    host.calls.clear();

    model
      ..openThread('a1')
      ..openThread('a1')
      ..openThread('a2');
    await settle();

    expect(model['a1']!.thread.map((line) => line.text), ['Which version?', 'The third.']);
    expect(methods(host), ['asks/read']);
    // A list read again holds the same revision without them.
    model.openThread('a1');
    await model.refresh();
    expect(model['a1']!.thread, hasLength(2));
    expect(methods(host), ['asks/read', 'asks/watch', 'asks/list']);
  });

  test('a list the host refuses is said, and read on the next try', () async {
    final host = FakeAsks()..add(wireAsk('a1'));
    var refuse = true;
    final model = AsksModel(_Refusing(host.host(), () => refuse));
    addTearDown(model.dispose);

    await model.start();
    expect(model.loaded, isFalse);
    expect(model.error, contains('grant'));

    refuse = false;
    await model.refresh();
    expect(model.loaded, isTrue);
    expect(model.error, isNull);
  });
}
