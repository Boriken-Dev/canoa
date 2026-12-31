import 'dart:convert';
import 'package:caney/window_files.dart' show FileDropArea, FilePasteArea, PickedFiles;
import 'package:canoa/chat/attach_drop.dart';
import 'package:canoa/chat/composer.dart';
import 'package:canoa/config/canoa_config.dart';
import 'dart:io';

import 'package:caney/shell.dart' show ShellNotices, ShellNoticesScope;
import 'package:canoa/acp/local_agent.dart' show localFileSize;
import 'package:canoa/session_store.dart';
import 'package:canoa/theme/look.dart';
import 'package:material_ui/material_ui.dart';
import 'package:flutter_test/flutter_test.dart';

import 'fixtures/test_files.dart';
import 'fixtures/window_file.dart';

Future<ChatSession> _draft(WidgetTester tester, SessionStore store) async {
  addTearDown(store.dispose);
  return store.createDraft()
    ..peerId = 'local:claude'
    ..agent = 'Desk';
}

Widget _around(Widget child) => MaterialApp(
  theme: lookNamed(const CanoaConfig().look).theme(Brightness.dark),
  home: Scaffold(body: child),
);

void main() {
  testWidgets('the attach button asks the picker for the view the composer is drawn in', (tester) async {
    final store = SessionStore();
    final session = await _draft(tester, store);
    final input = TextEditingController();
    addTearDown(input.dispose);
    final asked = <int?>[];
    final kit = ComposerKit(
      pickFiles: (context) async {
        asked.add(View.of(context).viewId);
        return PickedFiles([TextWindowFile('notes.txt', 'hello')]);
      },
    );
    await tester.pumpWidget(_around(Align(
      alignment: Alignment.bottomCenter,
      child: SessionComposer(store: store, session: session, controller: input, kit: kit, onSend: () {}),
    )));
    await tester.tap(find.byKey(const Key('composer-plus')));
    await tester.pump();
    await tester.pump();
    await tester.tap(find.text('Add files or images…'));
    await tester.pump();
    await tester.pump();
    expect(asked, [tester.view.viewId]);
    expect(session.attachments.map((file) => file.name), ['notes.txt']);
  });

  testWidgets('on a desktop a conversation is caney\'s drop area where paths can be read, and nothing without them', (tester) async {
    final store = SessionStore();
    final session = await _draft(tester, store);
    await tester.pumpWidget(_around(AttachDrop(store: store, session: session, kit: const ComposerKit(), child: const Text('here'))));
    expect(find.byType(FileDropArea), findsNothing);
    expect(find.text('here'), findsOneWidget);
    expect(await dropFiles(tester, ['notes.txt'], tester.getCenter(find.text('here'))), isFalse, reason: 'nothing takes it');
    await tester.pumpWidget(_around(AttachDrop(store: store, session: session, kit: ComposerKit(statFile: (_) async => 1), child: const Text('here'))));
    expect(find.byType(FileDropArea), findsOneWidget);
  });

  testWidgets('a file dropped on a desktop conversation is added by its path, and a folder is answered as a path is', (tester) async {
    final dir = Directory.systemTemp.createTempSync('canoa-drop');
    addTearDown(() => dir.deleteSync(recursive: true));
    final file = File('${dir.path}${Platform.pathSeparator}notes.txt')..writeAsStringSync('hello notes');
    final folder = Directory('${dir.path}${Platform.pathSeparator}docs')..createSync();
    final store = SessionStore();
    final session = await _draft(tester, store);
    final notices = ShellNotices();
    addTearDown(notices.dispose);
    // The size of a path as the desktop app reads it: a folder has none.
    const kit = ComposerKit(statFile: localFileSize);
    await tester.pumpWidget(_around(ShellNoticesScope(
      notices: notices,
      child: AttachDrop(store: store, session: session, kit: kit, child: const SizedBox.expand(child: Text('here'))),
    )));
    final here = tester.getCenter(find.text('here'));
    await tester.runAsync(() async {
      expect(await dropFiles(tester, [file.path], here), isTrue);
      await Future<void>.delayed(const Duration(milliseconds: 50));
    });
    await tester.pump();
    expect(session.attachments.map((item) => (item.name, item.path, item.size)), [('notes.txt', file.path, 11)]);
    await tester.runAsync(() async {
      expect(await dropFiles(tester, [folder.path], here), isTrue);
      await Future<void>.delayed(const Duration(milliseconds: 50));
    });
    await tester.pump();
    expect(session.attachments, hasLength(1));
    expect(notices.current?.text, 'docs cannot be read.');
  });

  testWidgets('in a browser a conversation is a file drop area, and what is dropped on it is attached once', (tester) async {
    final store = SessionStore();
    final session = await _draft(tester, store);
    await tester.pumpWidget(_around(AttachDrop(store: store, session: session, kit: const ComposerKit(), desktop: false, child: const Text('here'))));
    final area = tester.widget<FileDropArea>(find.byType(FileDropArea));
    area.onFiles([TextWindowFile('notes.txt', 'hello')]);
    await tester.pump();
    await tester.pump();
    expect(session.attachments.map((file) => file.name), ['notes.txt']);
  });

  testWidgets('in a browser a file pasted into the composer is attached to its conversation', (tester) async {
    final store = SessionStore();
    final session = await _draft(tester, store);
    final input = TextEditingController();
    addTearDown(input.dispose);
    await tester.pumpWidget(_around(Align(
      alignment: Alignment.bottomCenter,
      child: SessionComposer(store: store, session: session, controller: input, kit: const ComposerKit(), onSend: () {}, desktop: false),
    )));
    final area = tester.widget<FilePasteArea>(find.byType(FilePasteArea));
    expect(area.enabled, isTrue);
    area.onFiles([TextWindowFile.bytes('shot.png', base64Decode('iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mP8z8BQDwAEhQGAhWpt1wAAAABJRU5ErkJggg=='), mimeType: 'image/png')]);
    await tester.pump();
    await tester.pump();
    expect(session.attachments.map((file) => file.name), ['shot.png']);
  });
}
