// What goes with a message, from the composer: `+`, the clipboard (Ctrl+V), and files dropped on the conversation. What
// the agent receives is checked in the content blocks it is sent, and what it does not take is said before Send. A paste key's
// files and pictures and a drop come through caney, over caney's `TestDesktopFiles`.
import 'dart:io';

import 'package:caney/window_files.dart' show PickedFiles;
import 'package:canoa/chat/attach_drop.dart';
import 'package:canoa/session_store.dart';
import 'package:material_ui/material_ui.dart';
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';

import 'fixtures/app_fixture.dart';
import 'fixtures/test_files.dart';
import 'fixtures/options_agent.dart';
import 'fixtures/store_fixtures.dart' show PlatformTolerant;
import 'fixtures/window_file.dart';

/// A PNG of one pixel.
final Uint8List _png = Uint8List.fromList(const [
  0x89, 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A, 0x0A, 0x00, 0x00, 0x00, 0x0D, 0x49, 0x48, 0x44, 0x52, 0x00, 0x00, 0x00, 0x01,
  0x00, 0x00, 0x00, 0x01, 0x08, 0x06, 0x00, 0x00, 0x00, 0x1F, 0x15, 0xC4, 0x89, 0x00, 0x00, 0x00, 0x0D, 0x49, 0x44, 0x41,
  0x54, 0x78, 0x9C, 0x63, 0xF8, 0xCF, 0xC0, 0xF0, 0x1F, 0x00, 0x05, 0x00, 0x01, 0xFF, 0x89, 0x99, 0x3D, 0x1D, 0x00, 0x00,
  0x00, 0x00, 0x49, 0x45, 0x4E, 0x44, 0xAE, 0x42, 0x60, 0x82,
]);

/// Files on disk for the test, by name, with the sizes the app is told.
final class _Disk {
  _Disk() : dir = Directory.systemTemp.createTempSync('canoa-composer');
  final Directory dir;
  final sizes = <String, int>{};

  String file(String name, List<int> bytes) {
    final file = File('${dir.path}${Platform.pathSeparator}$name')..writeAsBytesSync(bytes);
    sizes[file.path] = bytes.length;
    return file.path;
  }

  /// Removes the folder. Windows refuses while something that just read a file still holds it, so this tries again, and a folder
  /// that stays held is left to the system's temporary files rather than failing a test that passed.
  Future<void> remove() async {
    for (var attempt = 0; attempt < 5; attempt++) {
      try {
        dir.deleteSync(recursive: true);
        return;
      } on FileSystemException {
        await Future<void>.delayed(const Duration(milliseconds: 100));
      }
    }
  }
}

Future<void> _paste(WidgetTester tester) async {
  await tester.tap(find.byType(TextField).last);
  await tester.sendKeyDownEvent(LogicalKeyboardKey.controlLeft);
  await tester.sendKeyEvent(LogicalKeyboardKey.keyV);
  await tester.sendKeyUpEvent(LogicalKeyboardKey.controlLeft);
  await settle(tester);
}

/// The Paste button of the `+` menu, clicked.
Future<void> _pasteButton(WidgetTester tester) async {
  await tester.tap(find.byKey(const Key('composer-plus')));
  await tester.pumpAndSettle();
  await tester.tap(find.byKey(const Key('paste')));
  await settle(tester);
}

Future<(SessionStore, OptionsAgent, FakeClipboard, _Disk)> _started(WidgetTester tester,
    {bool images = true, bool files = true, Size size = const Size(1280, 800)}) async {
  final disk = _Disk();
  addTearDown(disk.remove);
  final agent = OptionsAgent(images: images, files: files);
  final clipboard = FakeClipboard();
  final store = SessionStore();
  final notes = disk.file('notes.txt', 'hello notes'.codeUnits);
  final big = disk.file('big.log', List.filled(2 * 1024 * 1024, 97));
  final shot = disk.file('shot.png', _png);
  await pumpApp(tester, store, linked: agent.openLink, clipboard: clipboard, files: disk.sizes, size: size,
      pickFiles: (_) async => PickedFiles([TextWindowFile.at(notes), TextWindowFile.at(big), TextWindowFile.at(shot)]));
  await newSession(tester);
  await chooseSource(tester, 'Scripted');
  await send(tester, 'Say hello');
  return (store, agent, clipboard, disk);
}

List<dynamic> _lastPrompt(OptionsAgent agent) => agent.last('session/prompt')['params']['prompt'] as List<dynamic>;

/// Waits for [name] to be attached: an image is read from disk first, in several steps of real input and output.
Future<void> _attached(WidgetTester tester, String name) =>
    until(tester, () => find.byKey(ValueKey('attachment $name')).evaluate().isNotEmpty, '$name to be attached');

int _prompts(OptionsAgent agent) => agent.methods.where((method) => method == 'session/prompt').length;

/// Sends [text], and waits for the agent to have it: the files that go with it are read first.
Future<void> _sendWaiting(WidgetTester tester, OptionsAgent agent, String text) async {
  final before = _prompts(agent);
  await send(tester, text);
  await until(tester, () => _prompts(agent) > before, 'the agent to have the message');
}

void main() {
  setUpAll(() => goldenFileComparator = PlatformTolerant(Uri.file('${Directory.current.path}/test/composer_input_test.dart')));

  testWidgets('a pasted image becomes an image attachment and goes as ACP image content', (tester) async {
    final (store, agent, clipboard, _) = await _started(tester);
    clipboard.copiedImage = _png;
    final reads = testFiles.clipboardReads;
    await _paste(tester);
    expect(testFiles.clipboardReads, reads + 1, reason: 'the paste key is caney\'s');
    expect(find.byKey(const ValueKey('attachment Pasted image 1.png')), findsOneWidget);
    expect(find.widgetWithText(TextField, ''), findsWidgets, reason: 'no text was pasted for it');
    await _sendWaiting(tester, agent, 'What is this?');
    final prompt = _lastPrompt(agent);
    expect(prompt.map((block) => block['type']), ['text', 'image']);
    expect(prompt[1]['mimeType'], 'image/png');
    expect(store.selected!.attachments, isEmpty);
    await finish(tester);
  });

  testWidgets('copied files become attachments: small text embedded, a large file and a folder linked', (tester) async {
    final (_, agent, clipboard, disk) = await _started(tester);
    clipboard.copiedFiles = [for (final path in disk.sizes.keys) path];
    await _paste(tester);
    await _attached(tester, 'shot.png');
    expect(find.byKey(const ValueKey('attachment notes.txt')), findsOneWidget);
    expect(find.byKey(const ValueKey('attachment big.log')), findsOneWidget);
    expect(find.text('Larger than 1.0 MB: it goes as a link'), findsOneWidget, reason: 'said before Send');
    await _sendWaiting(tester, agent, 'Read these');
    final prompt = _lastPrompt(agent);
    expect(prompt.map((block) => block['type']), ['text', 'resource', 'resource_link', 'image']);
    expect(prompt[1]['resource']['text'], 'hello notes');
    expect(prompt[2]['uri'], Uri.file(disk.sizes.keys.elementAt(1)).toString());
    expect(prompt[2]['size'], 2 * 1024 * 1024);
    await finish(tester);
  });

  testWidgets('plain text stays text, and a very long paste becomes an attachment of its own', (tester) async {
    final (_, agent, clipboard, _) = await _started(tester);
    clipboard.copiedText = 'short words';
    await _paste(tester);
    expect(find.widgetWithText(TextField, 'short words'), findsOneWidget);
    clipboard.copiedText = 'x' * 9000;
    await _paste(tester);
    expect(find.byKey(const ValueKey('attachment Pasted text, 1 line')), findsOneWidget);
    expect(find.widgetWithText(TextField, 'short words'), findsOneWidget, reason: 'the long one did not flood the box');
    final before = _prompts(agent);
    await tester.tap(find.byTooltip('Send'));
    await until(tester, () => _prompts(agent) > before, 'the agent to have the message');
    final prompt = _lastPrompt(agent);
    expect(prompt.map((block) => block['type']), ['text', 'resource']);
    expect((prompt[1]['resource']['text'] as String).length, 9000);
    await finish(tester);
  });

  testWidgets('a picture copied with text: the text goes into the field once, and the picture is attached once beside it', (tester) async {
    final (store, agent, clipboard, _) = await _started(tester);
    clipboard
      ..copiedImage = _png
      ..copiedText = 'the chart';
    await _paste(tester);
    await _attached(tester, 'Pasted image 1.png');
    expect(find.widgetWithText(TextField, 'the chart'), findsOneWidget);
    expect(tester.widget<TextField>(find.byType(TextField).last).controller!.text, 'the chart', reason: 'once, not twice');
    expect(store.selected!.attachments, hasLength(1), reason: 'the key is not read again for the picture once the area took it');
    await _sendWaiting(tester, agent, 'the chart, and');
    expect(_lastPrompt(agent).map((block) => block['type']), ['text', 'image']);
    await finish(tester);
  });

  for (final (name, control) in [('V', true), ('V and Ctrl', false)]) {
    testWidgets('a paste key held until the clipboard answered pastes the text and attaches the picture once, with $name let go meanwhile', (tester) async {
      lateTestFiles();
      final (store, _, clipboard, _) = await _started(tester);
      clipboard
        ..copiedImage = _png
        ..copiedText = 'the chart';
      // With Ctrl up the field is told to paste, and reads the platform's text itself.
      tester.binding.defaultBinaryMessenger.setMockMethodCallHandler(SystemChannels.platform, (call) async => switch (call.method) {
        'Clipboard.getData' => {'text': 'the chart'},
        'Clipboard.hasStrings' => {'value': true},
        _ => null,
      });
      addTearDown(() => tester.binding.defaultBinaryMessenger.setMockMethodCallHandler(SystemChannels.platform, null));
      await tester.tap(find.byType(TextField).last);
      await tester.sendKeyDownEvent(LogicalKeyboardKey.controlLeft);
      await tester.sendKeyEvent(LogicalKeyboardKey.keyV);
      if (!control) await tester.sendKeyUpEvent(LogicalKeyboardKey.controlLeft);
      testFiles.answer();
      if (control) {
        await tester.pump();
        await tester.sendKeyUpEvent(LogicalKeyboardKey.controlLeft);
      }
      await _attached(tester, 'Pasted image 1.png');
      expect(tester.widget<TextField>(find.byType(TextField).last).controller!.text, 'the chart');
      expect(store.selected!.attachments, hasLength(1));
      await finish(tester);
    });
  }

  testWidgets('a file copied with its name as text: the file is attached and the name goes into the field once', (tester) async {
    final (store, _, clipboard, disk) = await _started(tester);
    clipboard
      ..copiedFiles = [disk.sizes.keys.first]
      ..copiedText = 'notes.txt';
    await _paste(tester);
    await _attached(tester, 'notes.txt');
    expect(tester.widget<TextField>(find.byType(TextField).last).controller!.text, 'notes.txt');
    expect(store.selected!.attachments, hasLength(1));
    await finish(tester);
  });

  testWidgets('the Paste button attaches the picture on the clipboard, read in the click, beside text and not as text', (tester) async {
    final (store, agent, clipboard, _) = await _started(tester);
    clipboard
      ..copiedImage = _png
      ..copiedText = 'the chart';
    final reads = testFiles.clipboardReads;
    await _pasteButton(tester);
    await _attached(tester, 'Pasted image 1.png');
    expect(testFiles.clipboardReads, reads + 1, reason: 'caney reads it, once');
    expect(tester.widget<TextField>(find.byType(TextField).last).controller!.text, isEmpty, reason: 'the picture was pasted, not the text');
    expect(store.selected!.attachments, hasLength(1));
    await _sendWaiting(tester, agent, 'What is this?');
    expect(_lastPrompt(agent).map((block) => block['type']), ['text', 'image']);
    await finish(tester);
  });

  testWidgets('the Paste button attaches copied files by their paths, with the checks of the attach button', (tester) async {
    final (_, agent, clipboard, disk) = await _started(tester);
    clipboard.copiedFiles = [for (final path in disk.sizes.keys) path];
    await _pasteButton(tester);
    await _attached(tester, 'shot.png');
    expect(find.byKey(const ValueKey('attachment notes.txt')), findsOneWidget);
    expect(find.text('Larger than 1.0 MB: it goes as a link'), findsOneWidget);
    await _sendWaiting(tester, agent, 'Read these');
    expect(_lastPrompt(agent).map((block) => block['type']), ['text', 'resource', 'resource_link', 'image']);
    await finish(tester);
  });

  testWidgets('the Paste button pastes the text when the clipboard has no file or is held by another program, and says nothing', (tester) async {
    final (store, _, clipboard, _) = await _started(tester);
    clipboard.copiedText = 'just words';
    await _pasteButton(tester);
    expect(tester.widget<TextField>(find.byType(TextField).last).controller!.text, 'just words');
    expect(store.selected!.attachments, isEmpty);
    clipboard
      ..copiedImage = _png
      ..copiedText = ' and more';
    testFiles.clipboardHeld = true;
    await _pasteButton(tester);
    expect(tester.widget<TextField>(find.byType(TextField).last).controller!.text, 'just words and more', reason: 'a refusal reads as nothing to attach');
    expect(store.selected!.attachments, isEmpty);
    expect(tester.takeException(), isNull);
    await finish(tester);
  });

  testWidgets('a file dropped on the conversation is attached', (tester) async {
    final (_, agent, _, disk) = await _started(tester);
    expect(await dropFiles(tester, [disk.sizes.keys.first], tester.getCenter(find.byType(AttachDrop).first)), isTrue);
    await settle(tester);
    expect(find.byKey(const ValueKey('attachment notes.txt')), findsOneWidget);
    await _sendWaiting(tester, agent, 'Dropped');
    expect(_lastPrompt(agent).map((block) => block['type']), ['text', 'resource']);
    await finish(tester);
  });

  testWidgets('+ adds files and a folder reference', (tester) async {
    final (_, agent, _, _) = await _started(tester);
    await tester.tap(find.byKey(const Key('composer-plus')));
    await tester.pumpAndSettle();
    await tester.tap(find.text('Add files or images…'));
    await _attached(tester, 'shot.png');
    await tester.tap(find.byKey(const Key('composer-plus')));
    await tester.pumpAndSettle();
    await tester.tap(find.text('Add a folder reference…'));
    await settle(tester);
    expect(find.byKey(const ValueKey('attachment repo')), findsOneWidget);
    await _sendWaiting(tester, agent, 'All of it');
    expect(_lastPrompt(agent).map((block) => block['type']), ['text', 'resource', 'resource_link', 'image', 'resource_link']);
    expect(_lastPrompt(agent).last['uri'], Uri.directory('/work/repo').toString());
    await finish(tester);
  });

  testWidgets('an image for an agent that takes none is refused before Send, or linked where it has a file', (tester) async {
    final (store, agent, clipboard, disk) = await _started(tester, images: false);
    clipboard.copiedImage = _png;
    await _paste(tester);
    expect(find.text('Scripted does not take images.'), findsOneWidget);
    expect(store.selected!.attachments, isEmpty, reason: 'nothing kept that cannot go');
    clipboard
      ..copiedImage = null
      ..copiedFiles = [disk.sizes.keys.last];
    await _paste(tester);
    await _attached(tester, 'shot.png');
    expect(find.text('shot.png: Scripted does not take images: it goes as a link to the file'), findsOneWidget);
    await _sendWaiting(tester, agent, 'Look');
    expect(_lastPrompt(agent).map((block) => block['type']), ['text', 'resource_link']);
    await finish(tester);
  });

  for (final (label, size) in [('phone', const Size(390, 844)), ('desktop', const Size(1280, 800))]) {
    testWidgets('the attachments row draws at $label width', (tester) async {
      final (_, _, clipboard, disk) = await _started(tester, images: false, size: size);
      clipboard.copiedFiles = [for (final path in disk.sizes.keys) path];
      await _paste(tester);
      await _attached(tester, 'shot.png');
      clipboard
        ..copiedFiles = const []
        ..copiedText = 'y' * 9000;
      await _paste(tester);
      expect(tester.takeException(), isNull);
      await expectLater(find.byType(MaterialApp), matchesGoldenFile('goldens/attachments_$label.png'));
      await finish(tester);
    });
  }

  for (final (label, size) in [('phone', const Size(390, 844)), ('desktop', const Size(1280, 800))]) {
    testWidgets('an image is a picture card above the text, and typing turns the microphone into Send, at $label width', (tester) async {
      final (_, _, clipboard, _) = await _started(tester, size: size);
      expect(find.byKey(const Key('dictate')), findsOneWidget, reason: 'nothing typed: the microphone');
      expect(find.byTooltip('Send'), findsNothing);
      clipboard.copiedImage = _png;
      await _paste(tester);
      await _attached(tester, 'Pasted image 1.png');
      await tester.enterText(find.byType(TextField).last, 'look how simple that looks');
      await tester.pump();
      final card = tester.getRect(find.byKey(const ValueKey('attachment Pasted image 1.png')));
      final box = tester.getRect(find.byKey(const Key('composer')));
      expect(find.byType(Image), findsWidgets, reason: 'the picture itself');
      expect(box.contains(card.center), isTrue);
      expect(card.bottom, lessThan(tester.getTopLeft(find.byType(TextField).last).dy), reason: 'above the text');
      expect(find.byTooltip('Send'), findsOneWidget);
      expect(find.byKey(const Key('dictate')), findsNothing);
      expect(tester.takeException(), isNull);
      await expectLater(find.byType(MaterialApp), matchesGoldenFile('goldens/composer_picture_$label.png'));
      await tester.tap(find.byTooltip('Remove Pasted image 1.png'));
      await tester.pump();
      expect(find.byKey(const ValueKey('attachment Pasted image 1.png')), findsNothing, reason: 'the x takes it back');
      await finish(tester);
    });
  }
}
