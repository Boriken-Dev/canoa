// A long conversation with one message streaming into it, in the whole app: what a test counts of the work each update makes, and
// what the integration test times. The agent is in memory (as `scripted_agent.dart` has it); nothing leaves the process.
import 'dart:async';

import 'package:canoa/config/canoa_config.dart';
import 'package:canoa/shell/canoa_layout.dart';
import 'package:canoa/session_store.dart';
import 'package:coqui_acp_chat_ui/coqui_acp_chat_ui.dart' show ChatTranscript, ChatTranscriptState;
// The chat's widget for a growing reply is not exported.
// ignore: implementation_imports
import 'package:coqui_acp_chat_ui/src/growing_markdown.dart' show GrowingMarkdown;
import 'package:flutter/widgets.dart';
import 'package:flutter_markdown_plus/flutter_markdown_plus.dart' show MarkdownBody;
import 'package:flutter_test/flutter_test.dart';

import 'app_fixture.dart';
import 'scripted_agent.dart';

/// How much of a conversation there is before the streamed message, and how many updates the message is made of.
const historyEntries = 500;
const streamedUpdates = 100;
const railSessions = 60;

/// What the widget tree did while it was counting: every widget rebuilt (by its type), and the work the chat's transcript does
/// each time it is rebuilt.
final class WorkCounts {
  /// Widgets rebuilt, by the name of their type.
  final byType = <String, int>{};

  /// Widgets rebuilt, whatever their type.
  int rebuilt = 0;

  /// What the transcript's own fold counted: the turns it folded again, the turns it handed out as they were, and the entries its
  /// folds went over in all. Read with [RebuildCounter.readFold], as the fold keeps them.
  int folds = 0, keptTurns = 0, foldedEntries = 0;

  /// Times a markdown text was parsed: a text shown for the first time, or one whose words or style changed.
  int markdownParses = 0;

  /// Times the store told its listeners.
  int notices = 0;

  /// Widgets rebuilt, by the region of the screen they are in (the closest of [RebuildCounter.regions] above them); only the
  /// updates a counter was asked to attribute are in it.
  final byRegion = <String, int>{};

  /// How many widgets of [type] were rebuilt.
  int of(String type) => byType[type] ?? 0;

  WorkCounts copy() => WorkCounts()
    ..byType.addAll(byType)
    ..rebuilt = rebuilt
    ..folds = folds
    ..keptTurns = keptTurns
    ..foldedEntries = foldedEntries
    ..markdownParses = markdownParses
    ..notices = notices
    ..byRegion.addAll(byRegion);

  /// What happened after [before], by difference.
  WorkCounts since(WorkCounts before) {
    final out = WorkCounts()
      ..rebuilt = rebuilt - before.rebuilt
      ..folds = folds - before.folds
      ..keptTurns = keptTurns - before.keptTurns
      ..foldedEntries = foldedEntries - before.foldedEntries
      ..markdownParses = markdownParses - before.markdownParses
      ..notices = notices - before.notices;
    for (final MapEntry(:key, :value) in byType.entries) {
      final seen = value - (before.byType[key] ?? 0);
      if (seen != 0) out.byType[key] = seen;
    }
    for (final MapEntry(:key, :value) in byRegion.entries) {
      final seen = value - (before.byRegion[key] ?? 0);
      if (seen != 0) out.byRegion[key] = seen;
    }
    return out;
  }

  /// The types rebuilt most, as "Type n" lines.
  List<String> top(int count) {
    final sorted = byType.entries.toList()..sort((a, b) => b.value.compareTo(a.value));
    return [for (final entry in sorted.take(count)) '${entry.key} ${entry.value}'];
  }
}

/// Counts what the framework rebuilds from [install] to [uninstall].
final class RebuildCounter {
  /// The parts of the screen a rebuilt widget is told to belong to, when [attribute] is set: the nearest of these above it.
  static const regions = {
    'SessionRail', 'ChatTranscript', 'SessionComposer', 'SessionActivityStrip', 'UsageFooter', 'ConversationView', 'RailFoot',
    'CanoaFrame', 'CanoaHome', 'MaterialApp',
  };

  final counts = WorkCounts();

  /// Whether each rebuilt widget is attributed to a region: it walks the widget's ancestors, so it is for a sample of updates.
  bool attribute = false;
  final _parsed = Expando<(String, Object)>('markdown parsed');
  RebuildDirtyWidgetCallback? _before;
  var _on = false;

  void install() {
    _before = debugOnRebuildDirtyWidget;
    _on = true;
    debugOnRebuildDirtyWidget = (element, builtOnce) {
      _before?.call(element, builtOnce);
      if (!_on) return;
      final widget = element.widget;
      counts.rebuilt++;
      final name = widget.runtimeType.toString();
      counts.byType[name] = (counts.byType[name] ?? 0) + 1;
      if (attribute) {
        var region = 'other';
        element.visitAncestorElements((ancestor) {
          final type = ancestor.widget.runtimeType.toString();
          if (!regions.contains(type)) return true;
          region = type;
          return false;
        });
        counts.byRegion[region] = (counts.byRegion[region] ?? 0) + 1;
      }
      // The words and the style sheet a markdown widget draws: the chat's own for a reply that grows, which reads it from its
      // last block on, the package's for every other text.
      final drawn = switch (widget) {
        MarkdownBody() => (widget.data, widget.styleSheet ?? Object()),
        GrowingMarkdown() => (widget.data, widget.styleSheet as Object),
        _ => null,
      };
      if (drawn != null) {
        // It reads in its first build, and again when its words or its style sheet differ from the last build's.
        if (_parsed[element] != drawn) counts.markdownParses++;
        _parsed[element] = drawn;
      }
    };
  }

  /// Reads the counters of the shown transcript's fold into [counts], which are the fold's own and add up from the transcript's first
  /// build; a count is the difference of two reads.
  void readFold(WidgetTester tester) {
    final fold = tester.state<ChatTranscriptState>(find.byType(ChatTranscript)).fold;
    counts
      ..folds = fold.foldedTurns
      ..keptTurns = fold.keptTurns
      ..foldedEntries = fold.visited;
  }

  void uninstall() {
    _on = false;
    debugOnRebuildDirtyWidget = _before;
  }
}

/// The app with [railSessions] sessions in its rail and a conversation of [historyEntries] entries in front, a scripted agent behind it.
final class StreamedTurn {
  StreamedTurn(this.tester, this.store, this.agent, this.session);

  final WidgetTester tester;
  final SessionStore store;
  final ScriptedAgent agent;
  final ChatSession session;

  /// One update of the streamed message: a few words, now and then code. Always the same, so a count is the same on every run.
  static String chunkOf(int i) => switch (i % 40) {
    0 => '\n\n```dart\nfinal total$i = add($i, ${i + 1});\n```\n\n',
    10 => ' `value$i`',
    20 => '\n- item $i',
    _ => ' word$i',
  };

  /// Sends update number [i] of the streamed message and draws one frame once the store has it, so that no update shares a
  /// frame with another however long it takes to arrive.
  Future<void> stream(int i) async {
    final chunk = chunkOf(i);
    var received = false;
    void heard() => received = received || session.messages.last.text.endsWith(chunk);

    store.addListener(heard);
    try {
      agent.update({'sessionUpdate': 'agent_message_chunk', 'content': {'type': 'text', 'text': chunk}});
      final waited = Stopwatch()..start();
      while (!received && waited.elapsed < const Duration(minutes: 2)) {
        // The link runs partly in the test's zone, which [idle] runs without drawing, and partly in the real one.
        await tester.idle();
        await tester.runAsync(() => Future<void>.delayed(const Duration(milliseconds: 1)));
      }
    } finally {
      store.removeListener(heard);
    }
    expect(received, isTrue, reason: 'update $i reached the store');
    await tester.pump();
  }
}

/// Builds the scene: the rail, the conversation, and the first message of the turn under way. Nothing is counted yet.
///
/// [visited] are sections the person looked at first and came back from: the frame keeps each built from then on.
Future<StreamedTurn> pumpStreamedTurn(
  WidgetTester tester, {
  int entries = historyEntries,
  int rail = railSessions,
  List<String> visited = const [],
  CanoaConfig config = const CanoaConfig(agents: [scripted]),
}) async {
  final store = SessionStore();
  addTearDown(store.dispose);
  for (var i = 0; i < rail - 1; i++) {
    store.addProviderSession(title: 'Earlier $i', agent: 'Scripted', peerId: 'peer', remoteSessionId: 'earlier-$i');
  }
  final layout = CanoaLayout(store: MemoryLayoutStore());
  await pumpApp(tester, store, config: config, size: const Size(1500, 900), layout: layout);
  for (final section in visited) {
    layout.select(section);
    await tester.runAsync(() => Future<void>.delayed(const Duration(milliseconds: 50)));
    await tester.pump(const Duration(milliseconds: 300));
  }
  layout.select(CanoaLayout.conversations);
  await tester.pump(const Duration(milliseconds: 300));
  final agent = ScriptedAgent();
  final session = await tester.runAsync(() => agent.start(store)) as ChatSession;
  await tester.pump();
  // Five entries for each turn of history: the person's words, an edit with its diff, a command, a read, and the answer.
  for (var turn = 0; turn < entries ~/ 5; turn++) {
    agent.update({'sessionUpdate': 'user_message_chunk', 'content': {'type': 'text', 'text': 'Change step $turn of the plan'}});
    agent.update({
      'sessionUpdate': 'tool_call', 'toolCallId': 'e$turn', 'title': 'Edit src/part$turn.dart', 'kind': 'edit', 'status': 'completed',
      'content': [
        {'type': 'diff', 'path': 'src/part$turn.dart', 'oldText': 'int f$turn() => $turn;\nint g() => 1;\n', 'newText': 'int f$turn() => $turn + 1;\nint g() => 1;\nint h() => 2;\n'},
      ],
    });
    agent.update({'sessionUpdate': 'tool_call', 'toolCallId': 'r$turn', 'title': 'dart test part$turn', 'kind': 'execute', 'status': 'completed'});
    agent.update({'sessionUpdate': 'tool_call', 'toolCallId': 'f$turn', 'title': 'Read src/part$turn.dart', 'kind': 'read', 'status': 'completed'});
    agent.update({
      'sessionUpdate': 'agent_message_chunk',
      'content': {'type': 'text', 'text': 'Step $turn is done: `f$turn` now adds one.\n\n```dart\nint f$turn() => $turn + 1;\n```\n\nThe tests pass.'},
    });
  }
  for (var i = 0; i < 50; i++) {
    await tester.runAsync(() => Future<void>.delayed(const Duration(milliseconds: 20)));
    await tester.pump();
    if (session.messages.length >= entries) break;
  }
  expect(session.messages.length, greaterThanOrEqualTo(entries), reason: 'the history arrived');
  // The person's message starts the turn, which the agent never ends: the session is working while the message streams.
  await tester.runAsync(() async {
    unawaited(store.sendText('Now write it all up', to: session));
    await Future<void>.delayed(const Duration(milliseconds: 20));
  });
  await tester.pump();
  expect(session.status, SessionStatus.working);
  // The streamed message exists from its first update; the updates that follow are what is counted.
  final turn = StreamedTurn(tester, store, agent, session);
  await turn.stream(1);
  return turn;
}
