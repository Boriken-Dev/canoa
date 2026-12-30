// What a conversation shows while it goes on, with the transcript keeping what it drew: the renderers are one object and the terminals
// one map, replaced only when what they were made from changed, so each thing here is something that must still reach the screen
// after the item it is in was drawn. Each test draws the conversation, changes the one thing, and looks again.
import 'dart:convert';

import 'package:caney/appearance.dart' show AppWordsScope;
import 'package:canoa/chat/composer.dart';
import 'package:canoa/chat/conversation_panels.dart';
import 'package:canoa/chat/conversation_view.dart';
import 'package:canoa/l10n/app_text.dart';
import 'package:canoa/popout/popout_hub.dart';
import 'package:canoa/session_store.dart';
import 'package:canoa/shell/app_palette.dart' show ConversationHandle;
import 'package:canoa/shell/canoa_layout.dart';
import 'package:canoa/shell/surface.dart';
import 'package:canoa/surfaces/files_surface.dart';
import 'package:canoa/theme/look.dart';
import 'package:canoa/voice/reply_reader.dart';
import 'package:canoa/voice/speech_output.dart' show SpeakChoices;
import 'package:coqui_acp_chat_ui/coqui_acp_chat_ui.dart' show AgentMarkdown, ChatDensity;
import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';

import 'fixtures/fake_session_agent.dart' show FakeFiles;
import 'fixtures/fake_voice.dart';
import 'fixtures/popout_windows.dart';
import 'fixtures/scripted_agent.dart';

/// Lets the agent's lines reach the app, then draws.
Future<void> _settle(WidgetTester tester) async {
  await tester.runAsync(() => Future<void>.delayed(const Duration(milliseconds: 30)));
  await tester.pump();
  await tester.pump(const Duration(milliseconds: 300));
}

Map<String, Object?> _said(String text) => {'sessionUpdate': 'agent_message_chunk', 'content': {'type': 'text', 'text': text}};

Map<String, Object?> _asked(String text) => {'sessionUpdate': 'user_message_chunk', 'content': {'type': 'text', 'text': text}};

String _bytes(String text) => base64Encode(utf8.encode(text));

/// Whether [text] is drawn anywhere, in a rich text too.
Finder _shown(String text) => find.textContaining(text, findRichText: true);

/// The conversation view over one agent's conversation, drawn as the app draws it: again with each notice of the store.
final class _Scene {
  _Scene._(this.store, this.agent, this.session, this.handle, this.surfaces, this.panels);

  final SessionStore store;
  final ScriptedAgent agent;
  final ChatSession session;
  final ConversationHandle handle;
  final WorkSurfaces surfaces;
  final ConversationPanels? panels;

  Brightness brightness = Brightness.dark;
  String language = 'en';
  ComposerKit kit = const ComposerKit();

  Widget app() => MaterialApp(
    debugShowCheckedModeBanner: false,
    theme: builtInLooks(ChatDensity.verbose).first.theme(brightness),
    home: AppWordsScope(
      words: AppText(language: language),
      child: Scaffold(
        body: ListenableBuilder(
          listenable: store,
          builder: (_, _) => ConversationView(
            store: store,
            narrow: false,
            handle: handle,
            layout: CanoaLayout(),
            surfaces: surfaces,
            kit: kit,
            panels: panels,
            welcome: const Text('Welcome'),
          ),
        ),
      ),
    ),
  );

  /// Plays [updates] to the conversation and draws.
  Future<void> feed(WidgetTester tester, List<Map<String, Object?>> updates) async {
    updates.forEach(agent.update);
    await _settle(tester);
  }
}

Future<_Scene> _scene(WidgetTester tester, {bool files = false, ComposerKit kit = const ComposerKit(), List<Map<String, Object?>> first = const []}) async {
  await tester.binding.setSurfaceSize(const Size(1200, 900));
  addTearDown(() => tester.binding.setSurfaceSize(null));
  final store = SessionStore();
  addTearDown(store.dispose);
  final agent = ScriptedAgent();
  final session = await tester.runAsync(() => agent.start(store)) as ChatSession;
  session.cwd = '/work';
  final handle = ConversationHandle();
  final surfaces = WorkSurfaces([if (files) FilesSurface((_) => FakeFiles())]);
  addTearDown(surfaces.dispose);
  final layout = CanoaLayout();
  final scene = _Scene._(store, agent, session, handle, surfaces, files ? ConversationPanels(store: store, surfaces: surfaces, layout: layout, handle: handle) : null)
    ..kit = kit;
  await tester.pumpWidget(scene.app());
  await scene.feed(tester, first);
  return scene;
}

void main() {
  testWidgets('a tool call\'s state and output follow it after its card was drawn and opened', (tester) async {
    final scene = await _scene(tester, first: [
      _asked('Read the notes'),
      {'sessionUpdate': 'tool_call', 'toolCallId': 't1', 'title': 'Read notes.txt', 'kind': 'read', 'status': 'in_progress', 'content': [{'type': 'content', 'content': {'type': 'text', 'text': 'compiling'}}]},
    ]);
    await tester.tap(find.text('Read notes.txt'));
    await tester.pump(const Duration(milliseconds: 400));
    expect(_shown('compiling'), findsOneWidget);
    expect(_shown('all green'), findsNothing);
    await scene.feed(tester, [
      {'sessionUpdate': 'tool_call_update', 'toolCallId': 't1', 'status': 'completed', 'content': [{'type': 'content', 'content': {'type': 'text', 'text': 'all green'}}]},
    ]);
    expect(_shown('all green'), findsOneWidget);
    expect(_shown('compiling'), findsNothing);
    await scene.feed(tester, [
      {'sessionUpdate': 'tool_call_update', 'toolCallId': 't1', 'title': 'Read notes.md', 'content': [{'type': 'content', 'content': {'type': 'text', 'text': 'all red'}}]},
    ]);
    expect(find.text('Read notes.md'), findsOneWidget);
    expect(find.text('Read notes.txt'), findsNothing);
    expect(_shown('all red'), findsOneWidget);
    expect(_shown('all green'), findsNothing);
  });

  testWidgets('a terminal that prints, and ends, is drawn again by what it printed', (tester) async {
    final scene = await _scene(tester, first: [
      _asked('Run it'),
      {'sessionUpdate': 'tool_call', 'toolCallId': 't1', 'title': 'Run echo', 'kind': 'execute', 'status': 'in_progress', 'content': [{'type': 'terminal', 'terminalId': 'term1'}]},
      {'sessionUpdate': 'terminal_update', 'terminalId': 'term1', 'command': 'echo hi'},
      {'sessionUpdate': 'terminal_update', 'terminalId': 'term1', 'output': {'data': _bytes('first line\n')}},
    ]);
    await tester.tap(find.text('Run echo'));
    await tester.pump(const Duration(milliseconds: 400));
    expect(_shown('first line'), findsOneWidget);
    await scene.feed(tester, [{'sessionUpdate': 'terminal_output_chunk', 'terminalId': 'term1', 'data': _bytes('second line\n')}]);
    expect(_shown('second line'), findsOneWidget, reason: 'the chunk printed into the same view the card already holds');
    // A second terminal joins; the first is still drawn.
    await scene.feed(tester, [
      {'sessionUpdate': 'tool_call', 'toolCallId': 't2', 'title': 'Run ls', 'kind': 'execute', 'status': 'in_progress', 'content': [{'type': 'terminal', 'terminalId': 'term2'}]},
      {'sessionUpdate': 'terminal_update', 'terminalId': 'term2', 'output': {'data': _bytes('listing\n')}},
    ]);
    await tester.tap(find.text('Run ls'));
    await tester.pump(const Duration(milliseconds: 400));
    expect(_shown('listing'), findsOneWidget);
    expect(_shown('second line'), findsOneWidget);
    await scene.feed(tester, [{'sessionUpdate': 'terminal_update', 'terminalId': 'term2', 'output': {'data': _bytes('listing\nmore listing\n')}}]);
    expect(_shown('more listing'), findsOneWidget);
  });

  testWidgets('a diff that is opened shows the change an update made to it', (tester) async {
    final scene = await _scene(tester, first: [
      _asked('Change it'),
      {'sessionUpdate': 'tool_call', 'toolCallId': 'e1', 'title': 'Edit calc.dart', 'kind': 'edit', 'status': 'completed', 'content': [
        {'type': 'diff', 'path': 'calc.dart', 'oldText': 'int a() => 1;\n', 'newText': 'int a() => 2;\n'},
      ]},
    ]);
    await tester.tap(find.text('Edit calc.dart').first);
    await tester.pump(const Duration(milliseconds: 400));
    expect(_shown('int a() => 2;'), findsWidgets);
    await scene.feed(tester, [
      {'sessionUpdate': 'tool_call_update', 'toolCallId': 'e1', 'content': [
        {'type': 'diff', 'path': 'calc.dart', 'oldText': 'int a() => 1;\n', 'newText': 'int a() => 3;\n'},
      ]},
    ]);
    expect(_shown('int a() => 3;'), findsWidgets);
    expect(_shown('int a() => 2;'), findsNothing);
  });

  testWidgets('the find bar marks the messages that match, and follows the query, a message that arrives, and its closing', (tester) async {
    final scene = await _scene(tester, first: [_asked('Check the alpha token'), _said('Found alpha in the config.'), _asked('And beta?')]);
    final marks = find.byWidgetPredicate(
      (widget) => widget is Container && widget.padding == const EdgeInsets.all(2) && widget.decoration is BoxDecoration && (widget.decoration! as BoxDecoration).border != null,
    );
    expect(marks, findsNothing);
    scene.handle.find!();
    await tester.pump();
    await tester.enterText(find.byKey(const Key('conversation-find-input')), 'alpha');
    await tester.pump();
    expect(marks, findsNWidgets(2));
    await tester.enterText(find.byKey(const Key('conversation-find-input')), 'beta');
    await tester.pump();
    expect(marks, findsOneWidget, reason: 'another query marks other messages');
    await tester.enterText(find.byKey(const Key('conversation-find-input')), 'alpha');
    await tester.pump();
    await scene.feed(tester, [_asked('One more alpha')]);
    expect(marks, findsNWidgets(3), reason: 'a message that arrives and matches is marked');
    await tester.tap(find.byKey(const Key('conversation-find-close')));
    await tester.pump(const Duration(milliseconds: 300));
    expect(marks, findsNothing);
  });

  testWidgets('a message that matches and is still being written stays marked as it grows', (tester) async {
    final scene = await _scene(tester, first: [_asked('Find me'), _said('The alpha')]);
    final marks = find.byWidgetPredicate(
      (widget) => widget is Container && widget.padding == const EdgeInsets.all(2) && widget.decoration is BoxDecoration && (widget.decoration! as BoxDecoration).border != null,
    );
    scene.handle.find!();
    await tester.pump();
    await tester.enterText(find.byKey(const Key('conversation-find-input')), 'alpha');
    await tester.pump();
    expect(marks, findsOneWidget);
    await scene.feed(tester, [_said(' token goes on')]);
    expect(_shown('token goes on'), findsOneWidget);
    expect(marks, findsOneWidget);
  });

  group('reading aloud', () {
    testWidgets('a reply with Play still has the workspace file links', (tester) async {
      final reader = ReplyReader(
        voice: () async => (output: FakeOutput('stand-in', 'Stand-in'), choices: const SpeakChoices()),
        player: FakePlayer(),
      );
      addTearDown(reader.dispose);
      await _scene(tester, files: true, kit: ComposerKit(reader: reader), first: [
        _asked('Find the guide'),
        _said('See [guide](doc/guide.md) and `doc/guide.md`.'),
      ]);
      expect(find.byKey(const Key('reply-play')), findsOneWidget);
      final reply = tester.widget<AgentMarkdown>(find.byType(AgentMarkdown));
      expect(reply.onFile, isNotNull);
      expect(reply.followsAlso!('doc/guide.md'), isTrue);
      expect(reply.words, isNotEmpty);
    });

    Future<(_Scene, FakeOutput, ReplyReader)> readable(WidgetTester tester, {bool Function()? offered}) async {
      final output = FakeOutput('stand-in', 'Stand-in', hold: true);
      final reader = ReplyReader(voice: () async => (output: output, choices: const SpeakChoices()), player: FakePlayer(), offered: offered);
      addTearDown(reader.dispose);
      final scene = await _scene(tester, kit: ComposerKit(reader: reader), first: [_asked('Question'), _said('It is done. Really.')]);
      return (scene, output, reader);
    }

    testWidgets('marks the reply being read, and unmarks it, in the item that was drawn before', (tester) async {
      final (scene, output, reader) = await readable(tester);
      expect(find.byKey(const Key('reply-play')), findsOneWidget);
      await tester.tap(find.byKey(const Key('reply-play')));
      await _settle(tester);
      expect(output.spoken, isNotEmpty);
      expect(find.byKey(const Key('reply-stop')), findsOneWidget);
      await scene.feed(tester, [_said(' Another sentence.')]);
      expect(find.byKey(const Key('reply-stop')), findsOneWidget, reason: 'the reply still being read after the message grew');
      await tester.tap(find.byKey(const Key('reply-stop')));
      await _settle(tester);
      expect(reader.busy, isFalse);
      expect(find.byKey(const Key('reply-play')), findsOneWidget);
    });

    testWidgets('offers Play on replies already shown once there is a voice to read with', (tester) async {
      var voice = false;
      final (scene, _, _) = await readable(tester, offered: () => voice);
      expect(find.byKey(const Key('reply-play')), findsNothing);
      voice = true;
      // Another message, so that the reply already shown is not itself what changed.
      await scene.feed(tester, [_asked('And another question')]);
      expect(find.byKey(const Key('reply-play')), findsOneWidget);
    });
  });

  group('going back to a message', () {
    testWidgets('is offered on the person\'s messages while the conversation can, and not once it cannot', (tester) async {
      final scene = await _scene(tester, first: [_asked('First'), _said('One.'), _asked('Second'), _said('Two.')]);
      scene.handle
        ..rewind = ((_, _, _) async => true)
        ..resend = ((_, _, _, _) async => true);
      var can = false;
      scene.handle.canRewind = (_) => can;
      await scene.feed(tester, [_said(' Again.')]);
      expect(find.byKey(const Key('turn-rewind')), findsNothing);
      can = true;
      await scene.feed(tester, [_said(' Again.')]);
      expect(find.byKey(const Key('turn-rewind')), findsNWidgets(2));
      can = false;
      await scene.feed(tester, [_said(' Again.')]);
      expect(find.byKey(const Key('turn-rewind')), findsNothing);
    });

    testWidgets('keeps each button on its own message when messages come before it, and hands over the turn it is', (tester) async {
      final scene = await _scene(tester, first: [_asked('First'), _said('One.')]);
      final back = <(int, String)>[];
      scene.handle
        ..rewind = ((_, turn, text) async {
          back.add((turn, text));
          return true;
        })
        ..resend = ((_, _, _, _) async => true)
        ..canRewind = ((_) => true);
      await scene.feed(tester, [_asked('Second'), _said('Two.'), _asked('Third')]);
      await tester.tap(find.byKey(const Key('turn-rewind')).at(1));
      await tester.pump();
      expect(back, [(1, 'Second')]);
    });
  });

  testWidgets('a file named by a card is opened in Files, from a card drawn before the panel was there to open it in', (tester) async {
    final scene = await _scene(tester, files: true, first: [
      _asked('Read it'),
      {'sessionUpdate': 'tool_call', 'toolCallId': 't1', 'title': 'Read notes.txt', 'kind': 'read', 'status': 'completed', 'locations': [{'path': 'notes.txt'}]},
    ]);
    final button = find.byTooltip('Open in Files');
    expect(button, findsOneWidget);
    expect(scene.surfaces.of(scene.session.id).find(FilesSurface.surfaceId), isNull);
    await tester.tap(button);
    await tester.pump();
    expect(scene.surfaces.of(scene.session.id).find(FilesSurface.surfaceId), isNotNull);
  });

  testWidgets('a change of language and of theme reaches the items that were drawn', (tester) async {
    final scene = await _scene(tester, first: [_asked('First'), _said('One.')]);
    scene.handle
      ..rewind = ((_, _, _) async => true)
      ..resend = ((_, _, _, _) async => true)
      ..canRewind = ((_) => true);
    await scene.feed(tester, [_said(' Two.')]);
    expect(find.byTooltip('Go back to before this message'), findsOneWidget);
    Color? bubble() => [
      for (final box in find.ancestor(of: find.text('First'), matching: find.byType(DecoratedBox)).evaluate())
        if ((box.widget as DecoratedBox).decoration case BoxDecoration(:final color?)) color,
    ].firstOrNull;
    final before = bubble();
    scene.language = 'es';
    await tester.pumpWidget(scene.app());
    await tester.pump(const Duration(milliseconds: 300));
    expect(find.byTooltip('Go back to before this message'), findsNothing);
    expect(find.byTooltip('Volver a antes de este mensaje'), findsOneWidget);
    scene.brightness = Brightness.light;
    await tester.pumpWidget(scene.app());
    await tester.pump(const Duration(milliseconds: 300));
    expect(before, isNotNull);
    expect(bubble(), isNot(before), reason: 'the message is drawn in the other theme\'s colours');
  });

  testWidgets('a conversation switched away from and back to has what happened in it meanwhile', (tester) async {
    final scene = await _scene(tester, first: [
      _asked('Run it'),
      {'sessionUpdate': 'tool_call', 'toolCallId': 't1', 'title': 'Run echo', 'kind': 'execute', 'status': 'in_progress', 'content': [{'type': 'terminal', 'terminalId': 'term1'}]},
      {'sessionUpdate': 'terminal_update', 'terminalId': 'term1', 'command': 'echo before'},
      {'sessionUpdate': 'terminal_update', 'terminalId': 'term1', 'output': {'data': _bytes('before\n')}},
    ]);
    final other = scene.store.addProviderSession(title: 'Other', agent: 'Scripted', peerId: 'peer', remoteSessionId: 'other');
    other.chat.addMessage(MessageRole.user, 'A different question');
    scene.store.select(scene.session.id);
    await _settle(tester);
    await tester.tap(find.text('Run echo'));
    await tester.pump(const Duration(milliseconds: 400));
    expect(_shown('before'), findsWidgets);
    scene.store.select(other.id);
    await _settle(tester);
    expect(_shown('A different question'), findsOneWidget);
    expect(_shown('before'), findsNothing);
    // The first conversation goes on while it is not shown.
    scene.agent.update({'sessionUpdate': 'terminal_output_chunk', 'terminalId': 'term1', 'data': _bytes('meanwhile\n')});
    await _settle(tester);
    scene.store.select(scene.session.id);
    await _settle(tester);
    expect(_shown('A different question'), findsNothing);
    await tester.tap(find.text('Run echo'));
    await tester.pump(const Duration(milliseconds: 400));
    expect(_shown('before'), findsWidgets);
    expect(_shown('meanwhile'), findsOneWidget);
  });

  testWidgets('in the conversation\'s own window a terminal, a tool call and a reply follow what the agent sends', (tester) async {
    await tester.binding.setSurfaceSize(const Size(900, 900));
    addTearDown(() => tester.binding.setSurfaceSize(null));
    final store = SessionStore();
    addTearDown(store.dispose);
    final agent = ScriptedAgent();
    final session = await tester.runAsync(() => agent.start(store)) as ChatSession;
    final windows = FakeWindows();
    final hub = PopoutHub(store, windows);
    addTearDown(hub.dispose);
    agent.update(_asked('Run it'));
    agent.update({'sessionUpdate': 'tool_call', 'toolCallId': 't1', 'title': 'Run echo', 'kind': 'execute', 'status': 'in_progress', 'content': [{'type': 'terminal', 'terminalId': 'term1'}]});
    agent.update({'sessionUpdate': 'terminal_update', 'terminalId': 'term1', 'output': {'data': _bytes('first line\n')}});
    agent.update({'sessionUpdate': 'terminal_update', 'terminalId': 'term1', 'command': 'echo hi'});
    agent.update({'sessionUpdate': 'tool_call', 'toolCallId': 't2', 'title': 'Read notes.txt', 'kind': 'read', 'status': 'in_progress', 'content': [{'type': 'content', 'content': {'type': 'text', 'text': 'compiling'}}]});
    await _settle(tester);
    await tester.runAsync(() => hub.moveToNewWindow(session));
    await showLiveWindow(tester, windows.opened.single);
    await _settle(tester);
    await tester.tap(find.text('Run echo'));
    await tester.tap(find.text('Read notes.txt'));
    await tester.pump(const Duration(milliseconds: 400));
    expect(_shown('first line'), findsOneWidget);

    agent.update({'sessionUpdate': 'terminal_output_chunk', 'terminalId': 'term1', 'data': _bytes('second line\n')});
    agent.update({'sessionUpdate': 'tool_call_update', 'toolCallId': 't2', 'content': [{'type': 'content', 'content': {'type': 'text', 'text': 'all green'}}]});
    agent.update(_said('Finished.'));
    await _settle(tester);
    expect(_shown('second line'), findsOneWidget);
    expect(_shown('all green'), findsOneWidget);
    expect(_shown('Finished.'), findsOneWidget);
  });
}
