// What one update of a streaming message costs the whole app: widgets rebuilt, the home and its pages built, the turns of the transcript folded
// again and kept (the fold's own counters), markdown parsed. Counts do not depend on the machine, so they are the measure;
// `integration_test/streamed_turn_test.dart` times it.
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

import 'package:canoa/config/canoa_config.dart';
import 'package:canoa/session_store.dart';
import 'package:coqui_acp_chat_ui/coqui_acp_chat_ui.dart';

import 'fixtures/app_fixture.dart' show scripted, pumpApp, newSession, chooseSource, send, until, finish;
import 'fixtures/delegation_scene.dart' show openScene, childUpdate;
import 'fixtures/options_agent.dart';
import 'fixtures/streamed_turn.dart';

/// How many of the updates are attributed to a region of the screen, which makes each of them slower to count.
const _sampled = 10;

/// What each update costs, per update, over [streamedUpdates].
typedef _Reached = Map<String, double>;

/// Streams the message into a scene whose person had looked at [visited] first, and returns what each update cost.
Future<(WorkCounts, int)> _measure(
  WidgetTester tester,
  String label, {
  List<String> visited = const [],
  CanoaConfig config = const CanoaConfig(agents: [scripted]),
}) async {
  final scene = await pumpStreamedTurn(tester, visited: visited, config: config);
  final counter = RebuildCounter()..install();
  addTearDown(counter.uninstall);
  var notices = 0;
  void heard() => notices++;
  scene.store.addListener(heard);

  counter.readFold(tester);
  final before = counter.counts.copy();
  for (var i = 2; i < 2 + streamedUpdates; i++) {
    counter.attribute = i < 2 + _sampled;
    await scene.stream(i);
  }
  counter.readFold(tester);
  final seen = counter.counts.since(before);
  scene.store.removeListener(heard);
  expect(scene.session.messages.last.text, contains('word${streamedUpdates + 1}'), reason: 'every update arrived');

  String each(int total, [int of = streamedUpdates]) => (total / of).toStringAsFixed(2);
  debugPrint('COUNTS [$label] per update over $streamedUpdates updates: '
      'widgets rebuilt ${each(seen.rebuilt)}, store notices ${each(notices)}, turns folded ${each(seen.folds)}, '
      'turns kept ${each(seen.keptTurns)}, entries folded ${each(seen.foldedEntries)}, markdown parses ${each(seen.markdownParses)}');
  debugPrint('COUNTS [$label] home ${each(seen.of('CanoaHome'))}, app ${each(seen.of('MaterialApp'))}, '
      'deferred pages ${each(seen.of('DeferredView'))}, rail ${each(seen.of('SessionRail'))}, '
      'conversation ${each(seen.of('ConversationView'))}');
  debugPrint('COUNTS [$label] regions, per update over the first $_sampled: '
      '${[for (final MapEntry(:key, :value) in seen.byRegion.entries) '$key ${each(value, _sampled)}'].join(', ')}');
  debugPrint('COUNTS [$label] top: ${seen.top(30).join(', ')}');

  await tester.pumpWidget(const SizedBox());
  await tester.pump(const Duration(seconds: 1));
  return (seen, notices);
}

/// Holds [seen] to [reached]. The counts do not depend on the machine, each update being drawn in a frame of its own; a few
/// widgets more or fewer are no fault, so a count may differ by this share and no more.
void _hold(WorkCounts seen, int notices, _Reached reached) {
  final measured = <String, int>{
    'store notices': notices,
    'turns folded': seen.folds,
    'turns kept': seen.keptTurns,
    'entries folded': seen.foldedEntries,
    'markdown parses': seen.markdownParses,
    'home builds': seen.of('CanoaHome'),
    'app builds': seen.of('MaterialApp'),
    'deferred pages built': seen.of('DeferredView'),
    'rail builds': seen.of('SessionRail'),
    'conversation builds': seen.of('ConversationView'),
  };
  expect(seen.rebuilt / streamedUpdates, lessThanOrEqualTo(960), reason: 'widgets rebuilt');
  for (final MapEntry(:key, :value) in reached.entries) {
    expect(measured[key]! / streamedUpdates, closeTo(value, value < 2 ? 0.02 : value * 0.03), reason: key);
  }
}

void main() {
  const timeout = Timeout(Duration(minutes: 20));

  testWidgets('the side chat keeps its visible history while an answer streams', (tester) async {
    final agent = OptionsAgent();
    final store = SessionStore();
    addTearDown(store.dispose);
    await pumpApp(tester, store, linked: agent.openLink);
    await newSession(tester);
    await chooseSource(tester, 'Scripted');
    await send(tester, 'Start the conversation');
    await until(tester, () => store.selected?.status == SessionStatus.connected, 'the parent to finish');
    agent.holdTurns = true;
    await send(tester, '/btw a question');
    await until(tester, () => agent.methods.where((method) => method == 'session/prompt').length == 2, 'the side prompt');
    final transcript = find.descendant(of: find.byKey(const Key('side-chat')), matching: find.byType(ChatTranscript));
    final counts = await _measureThread(tester, 'side', transcript, (update) async {
      agent.update(update);
      await tester.idle();
    });
    agent.finishTurn();
    await tester.tap(find.byKey(const Key('side-close')));
    await finish(tester);
    _holdThread(counts);
  });

  testWidgets('a child thread keeps its visible history while an answer streams', (tester) async {
    final scene = await openScene(tester, config: const CanoaConfig());
    addTearDown(scene.store.dispose);
    await scene.fourChildren();
    scene.store.openChild(scene.session, 'c0');
    await scene.settle();
    final counts = await _measureThread(tester, 'child', find.byKey(const ValueKey('thread-c0')), (update) async {
      scene.host.say(childUpdate('c0', update));
      await tester.idle();
      await tester.runAsync(() => Future<void>.delayed(const Duration(milliseconds: 2)));
    });
    await tester.pumpWidget(const SizedBox());
    _holdThread(counts);
  });

  testWidgets('each update of a streamed message of a long conversation is counted', (tester) async {
    final (seen, notices) = await _measure(tester, 'in front');
    _hold(seen, notices, {
      'store notices': 1,
      'turns folded': 1,
      'turns kept': 100,
      'entries folded': 2,
      'markdown parses': 1,
      'home builds': 0,
      'app builds': 0,
      'deferred pages built': 0,
      'rail builds': 0,
      'conversation builds': 1,
    });
  }, timeout: timeout);

  testWidgets('and after the person has looked at the other sections, which the frame keeps built', (tester) async {
    final (seen, notices) = await _measure(tester, 'visited', visited: ['hosts', 'terminal', 'store', 'settings']);
    _hold(seen, notices, {
      'store notices': 1,
      'turns folded': 1,
      'turns kept': 100,
      'entries folded': 2,
      'markdown parses': 1,
      'home builds': 0,
      'app builds': 0,
      'deferred pages built': 0,
      'rail builds': 0,
      'conversation builds': 1,
    });
  }, timeout: timeout);

  testWidgets('and with the look following the agent of the conversation shown, which the theme is built for', (tester) async {
    final (seen, notices) = await _measure(tester, 'following', config: const CanoaConfig(agents: [scripted], followProvider: true));
    _hold(seen, notices, {
      'store notices': 1,
      'turns folded': 1,
      'turns kept': 100,
      'entries folded': 2,
      'markdown parses': 1,
      'home builds': 0,
      'app builds': 0,
      'deferred pages built': 0,
      'rail builds': 0,
      'conversation builds': 1,
    });
  }, timeout: timeout);
}

Map<String, Object?> _words(String role, String text) => {
  'sessionUpdate': '${role}_message_chunk',
  'content': {'type': 'text', 'text': text},
};

const _threadUpdates = 20;

Future<WorkCounts> _measureThread(WidgetTester tester, String label, Finder transcript, Future<void> Function(Map<String, Object?>) update) async {
  for (var i = 0; i < 6; i++) {
    await update(_words('user', 'Question $i'));
    await update(_words('agent', 'Earlier answer $i'));
  }
  await update(_words('user', 'Last question'));
  await update(_words('agent', 'The answer'));
  await tester.pump();
  await tester.pump(const Duration(milliseconds: 300));
  final counter = RebuildCounter()..install();
  addTearDown(counter.uninstall);
  counter.readFold(tester, transcript);
  final before = counter.counts.copy();
  for (var i = 0; i < _threadUpdates; i++) {
    await update(_words('agent', ' word$i'));
    await tester.pump();
  }
  counter.readFold(tester, transcript);
  final seen = counter.counts.since(before);
  counter.uninstall();
  expect(tester.widget<ChatTranscript>(transcript).entries.last.text, endsWith(' word19'));
  debugPrint('COUNTS [$label] over $_threadUpdates updates: widgets ${seen.rebuilt}, entries rebuilt ${seen.of('TranscriptEntry')}, '
      'turns folded ${seen.folds}, turns kept ${seen.keptTurns}, entries folded ${seen.foldedEntries}');
  return seen;
}

void _holdThread(WorkCounts seen) {
  expect(seen.rebuilt / _threadUpdates, lessThanOrEqualTo(520), reason: 'widgets rebuilt per update');
  expect(seen.folds, _threadUpdates);
  expect(seen.keptTurns, greaterThanOrEqualTo(6 * _threadUpdates));
  expect(seen.foldedEntries, inInclusiveRange(_threadUpdates, 2 * _threadUpdates));
  expect(seen.of('TranscriptEntry'), lessThanOrEqualTo(2 * _threadUpdates));
}
