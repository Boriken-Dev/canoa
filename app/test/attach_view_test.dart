import 'package:caney/window_files.dart' show FileDropArea, FilePasteArea, PickedFiles;
import 'package:canoa/chat/attach_drop.dart';
import 'package:canoa/chat/composer.dart';
import 'package:canoa/config/canoa_config.dart';
import 'package:canoa/session_store.dart';
import 'package:canoa/theme/look.dart';
import 'package:desktop_drop/desktop_drop.dart';
import 'package:material_ui/material_ui.dart';
import 'package:flutter_test/flutter_test.dart';

import 'fixtures/window_file.dart';

Future<ChatSession> _draft(WidgetTester tester, SessionStore store) async {
  addTearDown(store.dispose);
  return store.createDraft()
    ..peerId = 'local:claude'
    ..agent = 'Desk';
}

Widget _around(Widget child) => MaterialApp(
  theme: themeFor(const CanoaConfig().look, Brightness.dark),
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

  testWidgets('a place for a file to be dropped on is the desktop drop target where paths can be read, and nothing without them', (tester) async {
    final store = SessionStore();
    final session = await _draft(tester, store);
    await tester.pumpWidget(_around(AttachDrop(store: store, session: session, kit: const ComposerKit(), child: const Text('here'))));
    expect(find.byType(DropTarget), findsNothing);
    expect(find.text('here'), findsOneWidget);
    await tester.pumpWidget(_around(AttachDrop(store: store, session: session, kit: ComposerKit(statFile: (_) async => 1), child: const Text('here'))));
    expect(find.byType(DropTarget), findsOneWidget);
  });

  testWidgets('in a browser a conversation is a file drop area, and what is dropped on it is attached once', (tester) async {
    final store = SessionStore();
    final session = await _draft(tester, store);
    await tester.pumpWidget(_around(AttachDrop(store: store, session: session, kit: const ComposerKit(), browser: true, child: const Text('here'))));
    expect(find.byType(DropTarget), findsNothing);
    final area = tester.widget<FileDropArea>(find.byType(FileDropArea));
    area.onFiles([TextWindowFile('notes.txt', 'hello')]);
    await tester.pump();
    await tester.pump();
    expect(session.attachments.map((file) => file.name), ['notes.txt']);
  });

  testWidgets('a file pasted into the composer is attached to its conversation', (tester) async {
    final store = SessionStore();
    final session = await _draft(tester, store);
    final input = TextEditingController();
    addTearDown(input.dispose);
    await tester.pumpWidget(_around(Align(
      alignment: Alignment.bottomCenter,
      child: SessionComposer(store: store, session: session, controller: input, kit: const ComposerKit(), onSend: () {}),
    )));
    final area = tester.widget<FilePasteArea>(find.byType(FilePasteArea));
    expect(area.enabled, isTrue);
    area.onFiles([TextWindowFile('shot.png', 'png', mimeType: 'image/png')]);
    await tester.pump();
    await tester.pump();
    expect(session.attachments.map((file) => file.name), ['shot.png']);
  });
}
