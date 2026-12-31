// The assistant's memories: the host's methods read as typed values, the list with its exposure mark, opening a memory with its
// earlier revisions, forgetting (confirmed and cancelled), clearing a mark, and the empty and error states. A stand-in answers the
// control methods; goldens are drawn in the test font, and with CANOA_SAMPLES_DIR set the same scenes are written with real fonts.
import 'dart:async';
import 'dart:io' show Directory;

import 'package:canoa/assistant/assistant.dart';
import 'package:canoa/assistant/assistant_panel.dart';
import 'package:canoa/assistant/memories.dart';
import 'package:canoa/assistant/memories_view.dart';
import 'package:canoa/desktop/control_client.dart' show ControlFailed, LinkEnded;
import 'package:canoa/l10n/app_text.dart';
import 'package:canoa/session_store.dart';
import 'package:canoa/shell/app_palette.dart' show ConversationHandle;
import 'package:canoa/shell/canoa_layout.dart';
import 'package:canoa/theme/look.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';

import 'fixtures/store_fixtures.dart' show PlatformTolerant;

const _day = 86400000;
final _base = DateTime.utc(2026, 12, 1, 9, 30).millisecondsSinceEpoch;

Map<String, Object?> _record(String id, String title, String text, {int revision = 1, int age = 0, List<String> exposures = const [], String? summary}) => {
  'id': id,
  'scope': 'person',
  'kind': 'memory',
  'title': title,
  'summary': summary,
  'topics': ['coffee'],
  'text': text,
  'revision': revision,
  'created_ms': _base - 3 * _day,
  'updated_ms': _base - age * _day,
  'updated_by': 'the person',
  'exposed': exposures.isNotEmpty,
  'exposures': exposures,
};

/// A host that answers the memory methods from a list it holds, and records what it was asked.
final class _Host {
  _Host(this.memories);

  final List<Map<String, Object?>> memories;
  final asked = <(String, Map<String, Object?>)>[];
  Object? failure;
  Map<String, Object?>? staleOn;

  Future<Object?> call(String method, Map<String, Object?> params) async {
    asked.add((method, params));
    if (failure case final why?) throw why;
    switch (method) {
      case 'memory/list':
        return {'memories': memories, 'total': memories.length, 'scopes': ['person']};
      case 'memory/read':
        return {'memory': memories.firstWhere((m) => m['id'] == params['id']), 'versions': []};
      case 'memory/versions':
        return {
          'id': params['id'],
          'revision': 2,
          'versions': [
            {'revision': 1, 'title': 'Coffee', 'summary': null, 'topics': ['coffee'], 'text': 'Likes tea.', 'updated_ms': _base - 5 * _day, 'updated_by': 'the person', 'exposed': false, 'exposures': <String>[]},
          ],
        };
      case 'memory/forget':
        memories.removeWhere((m) => m['id'] == params['id']);
        return {'outcome': 'forgotten', 'id': params['id']};
      case 'memory/clear':
        if (staleOn != null) throw const ControlFailed(-32002, 'the memory changed since it was read');
        final index = memories.indexWhere((m) => m['id'] == params['id']);
        memories[index] = {...memories[index], 'exposed': false, 'exposures': <String>[], 'revision': (memories[index]['revision']! as int) + 1};
        return {'outcome': 'kept', 'id': params['id'], 'scope': 'person', 'revision': memories[index]['revision']};
    }
    throw ControlFailed(-32601, 'no such method $method');
  }
}

List<Map<String, Object?>> _two() => [
  _record('m2', 'Mail from the landlord', 'The lease ends in March; ask about renewing.', revision: 2, age: 1, exposures: ['tool:canoa-mail/mail_read']),
  _record('m1', 'Coffee', 'Takes it black, no sugar.', age: 4, summary: 'How the person takes coffee'),
];

Widget _around(Widget child, {Brightness brightness = Brightness.light}) => MaterialApp(
  debugShowCheckedModeBanner: false,
  theme: canoaLook.theme(brightness),
  home: AppTextHost(language: 'en', child: Scaffold(body: child)),
);

Widget _view(_Host host, {Brightness brightness = Brightness.light}) => _around(
  MemoriesView(client: MemoryClient(host.call), clock: (ms) => DateTime.fromMillisecondsSinceEpoch(ms, isUtc: true)),
  brightness: brightness,
);

void main() {
  setUpAll(() => goldenFileComparator = PlatformTolerant(Uri.file('${Directory.current.path}/test/memories_test.dart')));

  group('the typed readers', () {
    test('a list, a record and its marks', () {
      final list = MemoryList.fromJson({'memories': _two(), 'total': 2, 'scopes': ['person']});
      expect(list.total, 2);
      expect(list.memories.first.exposed, isTrue);
      expect(list.memories.first.exposures, ['tool:canoa-mail/mail_read']);
      expect(list.memories.last.exposed, isFalse);
      expect(list.memories.last.summary, 'How the person takes coffee');
      expect(list.memories.last.heading, 'Coffee');
    });

    test('a memory with no title is headed by its first line', () {
      expect(MemoryRecord.fromJson(_record('m9', '', '\nFirst line\nsecond')).heading, 'First line');
    });

    test('an answer of another shape names what is wrong', () {
      expect(() => MemoryList.fromJson('no'), throwsFormatException);
      expect(() => MemoryList.fromJson({'total': 1}), throwsFormatException);
      expect(() => MemoryRecord.fromJson({..._record('m1', 't', 'x'), 'revision': 'two'}), throwsFormatException);
    });

    test('the client asks the host\'s methods with the id and the revision it read', () async {
      final host = _Host(_two());
      final client = MemoryClient(host.call);
      await client.forget('m1', 1);
      final outcome = await client.clear('m2', 2);
      expect(outcome.outcome, 'kept');
      expect(outcome.revision, 3);
      final versions = await client.versions('m1');
      expect(versions.versions.single.text, 'Likes tea.');
      expect(host.asked.map((e) => e.$1), ['memory/forget', 'memory/clear', 'memory/versions']);
      expect(host.asked.first.$2, {'id': 'm1', 'revision': 1});
    });
  });

  group('the view', () {
    testWidgets('lists each memory with when it was written, and the mark only on the exposed one', (tester) async {
      await tester.binding.setSurfaceSize(const Size(460, 800));
      addTearDown(() => tester.binding.setSurfaceSize(null));
      await tester.pumpWidget(_view(_Host(_two())));
      await tester.pumpAndSettle();
      expect(find.text('Mail from the landlord'), findsOneWidget);
      expect(find.text('Coffee'), findsOneWidget);
      expect(find.text('Written 2026-11-30 09:30'), findsOneWidget);
      expect(find.text('Written 2026-11-27 09:30'), findsOneWidget);
      expect(find.byKey(const Key('memory-mark-m2')), findsOneWidget);
      expect(find.text('Exposed to tool:canoa-mail/mail_read'), findsOneWidget);
      expect(find.text('Kept out of the assistant\'s context until cleared.'), findsOneWidget);
      expect(find.byKey(const Key('memory-mark-m1')), findsNothing);
      expect(find.byKey(const Key('memory-clear-m2')), findsOneWidget);
      expect(find.byKey(const Key('memory-clear-m1')), findsNothing);
    });

    testWidgets('a link that came back reads the list again', (tester) async {
      final back = StreamController<void>.broadcast();
      addTearDown(back.close);
      final host = _Host(_two())..failure = LinkEnded();
      await tester.pumpWidget(_around(MemoriesView(client: MemoryClient(host.call, reconnected: back.stream))));
      await tester.pumpAndSettle();
      expect(find.text('Coffee'), findsNothing);
      host.failure = null;
      back.add(null);
      await tester.pumpAndSettle();
      expect(find.text('Coffee'), findsOneWidget);
    });

    testWidgets('opening a memory reads it and its earlier revisions', (tester) async {
      await tester.binding.setSurfaceSize(const Size(460, 800));
      addTearDown(() => tester.binding.setSurfaceSize(null));
      final host = _Host(_two());
      await tester.pumpWidget(_view(host));
      await tester.pumpAndSettle();
      await tester.tap(find.byKey(const Key('memory-open-m1')));
      await tester.pumpAndSettle();
      expect(find.byKey(const Key('memory-dialog')), findsOneWidget);
      expect(find.text('Takes it black, no sugar.'), findsWidgets);
      expect(find.byKey(const Key('memory-version-1')), findsOneWidget);
      expect(find.text('Likes tea.'), findsOneWidget);
      expect(host.asked.map((e) => e.$1), containsAllInOrder(['memory/read', 'memory/versions']));
      await tester.tap(find.byKey(const Key('memory-dialog-close')));
      await tester.pumpAndSettle();
      expect(find.byKey(const Key('memory-dialog')), findsNothing);
    });

    testWidgets('forgetting asks first: cancel keeps the memory, confirm sends the revision and drops it from the list', (tester) async {
      await tester.binding.setSurfaceSize(const Size(460, 800));
      addTearDown(() => tester.binding.setSurfaceSize(null));
      final host = _Host(_two());
      await tester.pumpWidget(_view(host));
      await tester.pumpAndSettle();
      await tester.tap(find.byKey(const Key('memory-forget-m1')));
      await tester.pumpAndSettle();
      expect(find.byKey(const Key('memory-forget-dialog')), findsOneWidget);
      await tester.tap(find.byKey(const Key('memory-forget-cancel')));
      await tester.pumpAndSettle();
      expect(host.asked.where((e) => e.$1 == 'memory/forget'), isEmpty);
      expect(find.byKey(const Key('memory-m1')), findsOneWidget);

      await tester.tap(find.byKey(const Key('memory-forget-m1')));
      await tester.pumpAndSettle();
      await tester.tap(find.byKey(const Key('memory-forget-confirm')));
      await tester.pumpAndSettle();
      expect(host.asked.where((e) => e.$1 == 'memory/forget').single.$2, {'id': 'm1', 'revision': 1});
      expect(find.byKey(const Key('memory-m1')), findsNothing);
      expect(find.byKey(const Key('memory-m2')), findsOneWidget);
    });

    testWidgets('clearing a mark writes the memory again at the revision read, and the mark goes', (tester) async {
      await tester.binding.setSurfaceSize(const Size(460, 800));
      addTearDown(() => tester.binding.setSurfaceSize(null));
      final host = _Host(_two());
      await tester.pumpWidget(_view(host));
      await tester.pumpAndSettle();
      await tester.tap(find.byKey(const Key('memory-clear-m2')));
      await tester.pumpAndSettle();
      expect(host.asked.where((e) => e.$1 == 'memory/clear').single.$2, {'id': 'm2', 'revision': 2});
      expect(find.byKey(const Key('memory-mark-m2')), findsNothing);
      expect(find.byKey(const Key('memory-clear-m2')), findsNothing);
    });

    testWidgets('a refused change says why and leaves the list as the host has it', (tester) async {
      await tester.binding.setSurfaceSize(const Size(460, 800));
      addTearDown(() => tester.binding.setSurfaceSize(null));
      final host = _Host(_two())..staleOn = const {};
      await tester.pumpWidget(_view(host));
      await tester.pumpAndSettle();
      await tester.tap(find.byKey(const Key('memory-clear-m2')));
      await tester.pumpAndSettle();
      expect(find.byKey(const Key('memories-action-error')), findsOneWidget);
      expect(find.textContaining('the memory changed since it was read'), findsOneWidget);
      expect(find.byKey(const Key('memory-mark-m2')), findsOneWidget);
    });

    testWidgets('no memories shows the empty state', (tester) async {
      await tester.pumpWidget(_view(_Host([])));
      await tester.pumpAndSettle();
      expect(find.byKey(const Key('memories-empty')), findsOneWidget);
      expect(find.text('Nothing is remembered yet.'), findsOneWidget);
    });

    testWidgets('a host without the service says so, and Try again asks again', (tester) async {
      final host = _Host(_two())..failure = const ControlFailed(-32601, 'no such method memory/list');
      await tester.pumpWidget(_view(host));
      await tester.pumpAndSettle();
      expect(find.byKey(const Key('memories-error')), findsOneWidget);
      expect(find.textContaining('no such method memory/list'), findsOneWidget);
      host.failure = null;
      await tester.tap(find.byKey(const Key('memories-retry')));
      await tester.pumpAndSettle();
      expect(find.byKey(const Key('memories-error')), findsNothing);
      expect(find.byKey(const Key('memory-m1')), findsOneWidget);
    });

    for (final (name, size) in const [('desktop', Size(460, 800)), ('phone', Size(390, 844))]) {
      for (final brightness in Brightness.values) {
        testWidgets('golden: the list with a marked and an unmarked memory, $name, ${brightness.name}', (tester) async {
          await tester.binding.setSurfaceSize(size);
          addTearDown(() => tester.binding.setSurfaceSize(null));
          await tester.pumpWidget(_view(_Host(_two()), brightness: brightness));
          await tester.pumpAndSettle();
          await expectLater(find.byType(MaterialApp), matchesGoldenFile('goldens/memories_list_${name}_${brightness.name}.png'));
        });
      }
    }
  });

  group('the panel', () {
    testWidgets('its header opens the memories in place of the conversation, and back returns', (tester) async {
      await tester.binding.setSurfaceSize(const Size(1280, 800));
      addTearDown(() => tester.binding.setSurfaceSize(null));
      final host = _Host(_two());
      Future<Object?> call(String method, Map<String, Object?> params) async {
        if (method == 'assistant/open') throw const ControlFailed(-32002, 'the assistant\'s source is not running');
        if (method == 'assistant/info') return {'configured': true, 'source': 'Scripted', 'preset': 'assistant'};
        return host.call(method, params);
      }

      final controller = AssistantController(call, attach: (_) async => throw StateError('not reached'), widen: (_) {});
      addTearDown(controller.dispose);
      await tester.pumpWidget(_around(AssistantPanel(controller: controller, store: SessionStore(), layout: CanoaLayout(), handle: ConversationHandle())));
      await tester.runAsync(() async {
        await controller.refresh();
        await controller.show();
      });
      await tester.pumpAndSettle();
      expect(find.byKey(const Key('assistant-problem')), findsOneWidget);
      await tester.tap(find.byKey(const Key('assistant-memories')));
      await tester.pumpAndSettle();
      expect(find.byKey(const Key('memories-view')), findsOneWidget);
      expect(find.byKey(const Key('memory-m2')), findsOneWidget);
      await tester.tap(find.byKey(const Key('memories-back')));
      await tester.pumpAndSettle();
      expect(find.byKey(const Key('assistant-problem')), findsOneWidget);
    });
  });
}
