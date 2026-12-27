/// The "For you" views over a host's asks in memory, in the app's theme and words.
library;

import 'dart:convert';
import 'dart:typed_data';

import 'package:canoa/asks/asks_feature.dart';
import 'package:canoa/l10n/app_text.dart';
import 'package:canoa/served/host_files.dart' show HostFileRead;
import 'package:canoa/theme/look.dart';
import 'package:canoa_client/asks/ask.dart';
import 'package:canoa_client/asks/asks_model.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';

import '../../../clients/dart/canoa_client/test/asks_fake.dart';

export '../../../clients/dart/canoa_client/test/asks_fake.dart';

/// The clock the views count ages from: half an hour after the asks were made.
final now = DateTime(2026, 3, 14, 12, 30);
final _made = now.subtract(const Duration(minutes: 30)).millisecondsSinceEpoch;

/// Lets the link's messages arrive and the views draw them. Not `pumpAndSettle`, which a progress bar never lets return.
Future<void> settle(WidgetTester tester) async {
  for (var i = 0; i < 8; i++) {
    await tester.pump(const Duration(milliseconds: 40));
  }
}

/// A question with everything an agent can say of one, in [language].
Map<String, Object?> question(String id, {String language = 'en', String state = 'open', int revision = 1, String session = 's1', String workspace = 'c:/work/shop'}) => {
  ...wireAsk(
    id,
    title: language == 'es' ? '¿Qué base de datos usamos para el portal?' : 'Which database should the portal use?',
    state: state,
    revision: revision,
    session: session,
    workspace: workspace,
    at: _made,
    choices: const [('1', 'SQLite'), ('2', 'PostgreSQL')],
  ),
  'details': language == 'es'
      ? 'El portal necesita **una base de datos**. Probé con SQLite:\n\n- funciona con un solo anfitrión\n- no sirve para varios'
      : 'The portal needs **a store**. I tried SQLite:\n\n- it works with one host\n- it does not serve several',
  'meanwhile': language == 'es' ? 'Sigo con SQLite detrás de una interfaz.' : 'I go on with SQLite behind an interface.',
  'needed_by': language == 'es' ? 'antes de la versión' : 'before the release',
  'references': <Object?>['docs/store.md:3', 'https://example.org/portal', 'plan store_portal'],
  'agent': 'Claude',
};

/// A file of the host's as the views read one.
HostFileRead textFile(String path, String text) {
  final bytes = Uint8List.fromList(utf8.encode(text));
  return HostFileRead(path: path, name: path.split('/').last, size: bytes.length, kind: 'text', truncated: false, bytes: bytes);
}

final class AsksRig {
  AsksRig({FakeAsks? host, this.clock}) : host = host ?? FakeAsks();

  final FakeAsks host;
  final DateTime Function()? clock;

  /// The asks the person asked to open the conversation of, and the files read.
  final opened = <String>[];
  final read = <String>[];

  late final feature = window();

  /// One more window of the same host.
  AsksFeature window() {
    final model = AsksModel(host.host(), now: clock ?? () => now);
    final feature = AsksFeature(
      model,
      actions: AsksActions(
        conversationTitle: (ask) => ask.session == 's1' ? 'Portal store' : null,
        openConversation: (Ask ask) async => opened.add(ask.id),
        readFile: (path) async {
          read.add(path);
          return textFile(path, '# Store\n\nOne database for the portal.\n');
        },
      ),
    );
    addTearDown(feature.dispose);
    return feature;
  }

  /// [body] in the app's theme, read in [language].
  Widget app(Widget body, {String language = 'en', Brightness brightness = Brightness.dark}) => MaterialApp(
    debugShowCheckedModeBanner: false,
    theme: themeFor(LookId.canoa, brightness),
    builder: (context, child) => AppTextHost(language: language, child: child!),
    home: Scaffold(body: body),
  );

  /// Shows [body] at [size] once the asks are read.
  Future<void> show(WidgetTester tester, Widget body, {String language = 'en', Brightness brightness = Brightness.dark, Size size = const Size(800, 1000)}) async {
    await tester.binding.setSurfaceSize(size);
    addTearDown(() => tester.binding.setSurfaceSize(null));
    feature.model.start().ignore();
    await tester.pumpWidget(app(body, language: language, brightness: brightness));
    await settle(tester);
  }

  /// The methods called, but the reading ones.
  List<String> get changes => [for (final (method, _) in host.calls) if (method.startsWith('asks/') && method != 'asks/list' && method != 'asks/read') method];
}
