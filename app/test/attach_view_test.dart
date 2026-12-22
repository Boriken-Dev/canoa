import 'dart:typed_data';

import 'package:canoa/chat/attach_drop.dart';
import 'package:canoa/chat/composer.dart';
import 'package:canoa/config/canoa_config.dart';
import 'package:canoa/session_store.dart';
import 'package:canoa/shell/drop_guard.dart';
import 'package:canoa/theme/look.dart';
import 'package:desktop_drop/desktop_drop.dart';
import 'package:file_selector/file_selector.dart' show XFile;
import 'package:material_ui/material_ui.dart';
import 'package:flutter_test/flutter_test.dart';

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
      pickFiles: ({int? viewId}) async {
        asked.add(viewId);
        return [XFile.fromData(Uint8List.fromList('hello'.codeUnits), name: 'notes.txt', mimeType: 'text/plain')];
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
    expect(asked.single, isNotNull);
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

  testWidgets('the guard against a dropped file opening in a window draws what it is given and leaves nothing behind', (tester) async {
    await tester.pumpWidget(_around(const DropGuard(child: Text('window'))));
    expect(find.text('window'), findsOneWidget);
    await tester.pumpWidget(_around(const SizedBox()));
    expect(find.text('window'), findsNothing);
  });
}
