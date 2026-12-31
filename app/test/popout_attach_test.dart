// The composer of a conversation in a window of its own is the app's own: what goes with a message is attached there by the button,
// by a drop and by a paste, and goes with it, on the very objects the main window holds.
import 'dart:async';
import 'dart:io';

import 'package:canoa/chat/attach_drop.dart';
import 'package:canoa/chat/composer.dart';
import 'package:canoa/popout/popout_hub.dart';
import 'package:canoa/session_store.dart';
import 'package:caney/window_files.dart' show PickedFiles;
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';

import 'fixtures/app_fixture.dart' show FakeClipboard, settle, until;
import 'fixtures/test_files.dart';
import 'fixtures/popout_windows.dart';
import 'fixtures/scripted_agent.dart';
import 'fixtures/window_file.dart';

/// A PNG of one pixel.
final Uint8List _png = Uint8List.fromList(const [
  0x89, 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A, 0x0A, 0x00, 0x00, 0x00, 0x0D, 0x49, 0x48, 0x44, 0x52, 0x00, 0x00, 0x00, 0x01,
  0x00, 0x00, 0x00, 0x01, 0x08, 0x06, 0x00, 0x00, 0x00, 0x1F, 0x15, 0xC4, 0x89, 0x00, 0x00, 0x00, 0x0D, 0x49, 0x44, 0x41,
  0x54, 0x78, 0x9C, 0x63, 0xF8, 0xCF, 0xC0, 0xF0, 0x1F, 0x00, 0x05, 0x00, 0x01, 0xFF, 0x89, 0x99, 0x3D, 0x1D, 0x00, 0x00,
  0x00, 0x00, 0x49, 0x45, 0x4E, 0x44, 0xAE, 0x42, 0x60, 0x82,
]);

typedef _Scene = ({ScriptedAgent agent, ChatSession session, SessionStore store, FakeWindow window, List<int?> asked, FakeClipboard clipboard, PopoutHub hub});

/// A conversation of ana's in a window of its own, whose composer offers a picker that answers with `notes.txt`, and a clipboard.
Future<_Scene> _window(WidgetTester tester, {Size size = const Size(900, 900), Future<int?> Function(String)? statFile}) async {
  await tester.binding.setSurfaceSize(size);
  addTearDown(() => tester.binding.setSurfaceSize(null));
  final store = SessionStore();
  addTearDown(store.dispose);
  final agent = ScriptedAgent(takesFiles: true);
  final session = await tester.runAsync(() => agent.start(store)) as ChatSession;
  final asked = <int?>[];
  final clipboard = FakeClipboard();
  final windows = FakeWindows();
  final hub = PopoutHub(
    store,
    windows,
    kit: () => ComposerKit(
      statFile: statFile,
      clipboard: clipboard,
      pickFiles: (context) async {
        asked.add(View.of(context).viewId);
        return PickedFiles([TextWindowFile('notes.txt', 'hello notes', path: 'notes.txt')]);
      },
    ),
  );
  addTearDown(hub.dispose);
  await tester.runAsync(() => hub.moveToNewWindow(session));
  await showLiveWindow(tester, windows.opened.single);
  return (agent: agent, session: session, store: store, window: windows.opened.single, asked: asked, clipboard: clipboard, hub: hub);
}

/// Waits for something to be attached to [session], and for the window to draw it.
Future<void> _attached(WidgetTester tester, ChatSession session) async {
  await until(tester, () => session.attachments.isNotEmpty, 'something to be attached');
  await settle(tester);
}

List<dynamic> _lastPrompt(ScriptedAgent agent) => agent.sent.lastWhere((message) => message['method'] == 'session/prompt')['params']['prompt'] as List<dynamic>;

Future<void> _sendWith(WidgetTester tester, ScriptedAgent agent, String text) async {
  final before = agent.sent.where((message) => message['method'] == 'session/prompt').length;
  await tester.enterText(find.byType(TextField), text);
  await tester.pump();
  await tester.tap(find.byKey(const Key('composer-send')));
  await until(tester, () => agent.sent.where((message) => message['method'] == 'session/prompt').length > before, 'the agent to have the message');
  // What goes with a message leaves the draft once the agent has answered it.
  agent.reply(agent.sent.lastWhere((message) => message['method'] == 'session/prompt')['id'], {'stopReason': 'end_turn'});
  await settle(tester);
}

void main() {
  testWidgets('the attach button of a window asks the picker in the view the window is in, and the file goes with the message', (tester) async {
    final scene = await _window(tester);
    // The main window's composer for another conversation of the store, beside the window's.
    final other = scene.store.createDraft()..agent = 'Desk';
    expect(scene.store.canAttach(other), isTrue);

    await tester.tap(find.byKey(const Key('composer-plus')));
    await tester.pump();
    await tester.pump();
    await tester.tap(find.text('Add files or images…'));
    await _attached(tester, scene.session);

    expect(scene.asked, [tester.view.viewId]);
    expect(scene.session.attachments.map((item) => item.name), ['notes.txt']);
    expect(other.attachments, isEmpty, reason: 'what is attached in a window is that conversation\'s alone');
    expect(find.byKey(const ValueKey('attachment notes.txt')), findsOneWidget);

    await _sendWith(tester, scene.agent, 'Read it');
    expect(_lastPrompt(scene.agent).map((block) => block['type']), ['text', 'resource']);
    expect(scene.session.attachments, isEmpty);
    expect(find.byKey(const ValueKey('attachment notes.txt')), findsNothing);
  });

  testWidgets('a file dropped on a window\'s conversation is attached to it and goes with the message', (tester) async {
    final dir = Directory.systemTemp.createTempSync('canoa-window-drop');
    addTearDown(() => dir.deleteSync(recursive: true));
    final path = '${dir.path}${Platform.pathSeparator}dropped.txt';
    File(path).writeAsStringSync('dropped text');
    final scene = await _window(tester, statFile: (path) async => File(path).length());

    final place = tester.widget<AttachDrop>(find.byType(AttachDrop));
    expect(identical(place.session, scene.session), isTrue, reason: 'the place takes files for the conversation the window shows');
    // Dropped on the window's own view, through caney's drop target there.
    await tester.runAsync(() async {
      expect(await dropFiles(tester, [path], tester.getCenter(find.byType(AttachDrop))), isTrue);
    });
    await _attached(tester, scene.session);
    expect(scene.session.attachments.map((item) => item.name), ['dropped.txt']);
    expect(find.byKey(const ValueKey('attachment dropped.txt')), findsOneWidget);

    await _sendWith(tester, scene.agent, 'Look');
    final prompt = _lastPrompt(scene.agent);
    expect(prompt.map((block) => block['type']), ['text', 'resource']);
    expect(prompt[1]['resource']['text'], 'dropped text');
  });

  testWidgets('an image pasted in a window is attached to the conversation and goes with the message', (tester) async {
    final scene = await _window(tester);
    scene.clipboard.copiedImage = _png;
    final reads = testFiles.clipboardReads;
    await tester.tap(find.byType(TextField));
    await tester.sendKeyDownEvent(LogicalKeyboardKey.controlLeft);
    await tester.sendKeyEvent(LogicalKeyboardKey.keyV);
    await tester.sendKeyUpEvent(LogicalKeyboardKey.controlLeft);
    await _attached(tester, scene.session);
    expect(testFiles.clipboardReads, reads + 1, reason: 'the paste key is caney\'s, in the window\'s own composer');
    expect(find.byKey(const ValueKey('attachment Pasted image 1.png')), findsOneWidget);

    await _sendWith(tester, scene.agent, 'What is this?');
    final prompt = _lastPrompt(scene.agent);
    expect(prompt.map((block) => block['type']), ['text', 'image']);
    expect(prompt[1]['mimeType'], 'image/png');
    expect(scene.session.attachments, isEmpty);
  });

  testWidgets('a message that could not be sent is said, and its text is back in the field', (tester) async {
    final scene = await _window(tester);
    scene.session.remoteSessionId = null;
    await tester.enterText(find.byType(TextField), 'Go on');
    await tester.pump();
    await tester.tap(find.byKey(const Key('composer-send')));
    await settle(tester);
    await settle(tester);
    expect(find.textContaining('Not sent'), findsOneWidget);
    expect(tester.widget<TextField>(find.byType(TextField)).controller!.text, 'Go on');
  });

  testWidgets('Steer in a window stops the turn that runs and sends its message first', (tester) async {
    final scene = await _window(tester);
    unawaited(scene.store.sendText('First'));
    await until(tester, () => scene.session.status == SessionStatus.working, 'the turn to run');
    final first = scene.agent.sent.lastWhere((message) => message['method'] == 'session/prompt')['id'];
    await tester.enterText(find.byType(TextField), 'Instead this');
    await tester.pump();
    await tester.tap(find.byKey(const Key('composer-steer')));
    await until(tester, () => scene.agent.sent.any((message) => message['method'] == 'session/cancel'), 'the turn to be stopped');
    scene.agent.reply(first, {'stopReason': 'cancelled'});
    await until(tester, () => scene.agent.sent.where((message) => message['method'] == 'session/prompt').length == 2, 'the message to be sent');
    expect(_lastPrompt(scene.agent).first['text'], 'Instead this');
  });

  testWidgets('the composer of a window 360 pixels wide fits, with an attachment and the commands list open', (tester) async {
    final scene = await _window(tester, size: const Size(360, 700));
    await tester.tap(find.byKey(const Key('composer-plus')));
    await tester.pump();
    await tester.pump();
    await tester.tap(find.text('Add files or images…'));
    await _attached(tester, scene.session);
    await tester.enterText(find.byType(TextField), '/');
    await tester.pump();
    await tester.pump(const Duration(milliseconds: 300));
    expect(tester.takeException(), isNull);
    expect(find.byKey(const ValueKey('attachment notes.txt')), findsOneWidget);
    expect(tester.getRect(find.byType(SessionComposer)).width, lessThanOrEqualTo(360));
  });
}
