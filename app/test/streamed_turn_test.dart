// What one update of a streaming message costs the whole app: widgets rebuilt, the home and its pages built, the turns of the transcript folded
// again and kept (the fold's own counters), markdown parsed. Counts do not depend on the machine, so they are the measure;
// `integration_test/streamed_turn_test.dart` times it.
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

import 'package:canoa/config/canoa_config.dart';

import 'fixtures/app_fixture.dart' show scripted;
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
      'deferred pages ${each(seen.of('DeferredPage'))}, rail ${each(seen.of('SessionRail'))}, '
      'conversation ${each(seen.of('ConversationView'))}');
  debugPrint('COUNTS [$label] regions, per update over the first $_sampled: '
      '${[for (final MapEntry(:key, :value) in seen.byRegion.entries) '$key ${each(value, _sampled)}'].join(', ')}');
  debugPrint('COUNTS [$label] top: ${seen.top(30).join(', ')}');

  await tester.pumpWidget(const SizedBox());
  await tester.pump(const Duration(seconds: 1));
  return (seen, notices);
}

/// Holds [seen] to [reached]. The counts do not depend on the machine; what moves them a little is an update that reaches the app in
/// the same frame as the one before it, so a count may differ by this share and no more.
void _hold(WorkCounts seen, int notices, _Reached reached) {
  final measured = <String, int>{
    'widgets rebuilt': seen.rebuilt,
    'store notices': notices,
    'turns folded': seen.folds,
    'turns kept': seen.keptTurns,
    'entries folded': seen.foldedEntries,
    'markdown parses': seen.markdownParses,
    'home builds': seen.of('CanoaHome'),
    'app builds': seen.of('MaterialApp'),
    'deferred pages built': seen.of('DeferredPage'),
    'rail builds': seen.of('SessionRail'),
    'conversation builds': seen.of('ConversationView'),
  };
  for (final MapEntry(:key, :value) in reached.entries) {
    expect(measured[key]! / streamedUpdates, closeTo(value, value < 2 ? 0.02 : value * 0.03), reason: key);
  }
}

void main() {
  const timeout = Timeout(Duration(minutes: 20));

  testWidgets('each update of a streamed message of a long conversation is counted', (tester) async {
    final (seen, notices) = await _measure(tester, 'in front');
    _hold(seen, notices, {
      'widgets rebuilt': 1066,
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
      'widgets rebuilt': 1066,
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
      'widgets rebuilt': 1066,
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
