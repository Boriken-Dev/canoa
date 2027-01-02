// The Hosts section's knowledge search settings, `[host.kb]`: read via `config/layers` and written via `config/change`,
// preserving untouched keys beside the edited ones, and showing a refusal from the host.
import 'package:canoa/config/config_layers.dart' show decodeConfig;
import 'package:canoa/desktop/kb_offers.dart';
import 'package:canoa/desktop/knowledge_panel.dart';
import 'package:material_ui/material_ui.dart';
import 'package:flutter_test/flutter_test.dart';

/// Applies `config/change` ops to [doc] in place, removing empty tables just as the host's configuration store does.
Map<String, Object?> applyConfigOps(Map<String, Object?> doc, List<Map<String, Object?>> ops) {
  Object? copy(Object? value) => switch (value) {
    final Map<dynamic, dynamic> map => {for (final MapEntry(:key, :value) in map.entries) '$key': copy(value)},
    final List<dynamic> list => [for (final item in list) copy(item)],
    _ => value,
  };
  final out = copy(doc)! as Map<String, Object?>;
  for (final op in ops) {
    final path = (op['path']! as List).cast<String>();
    final value = op['value'];
    final chain = <Map<String, Object?>>[out];
    for (var i = 0; i < path.length - 1; i++) {
      final next = chain.last[path[i]];
      if (next is Map<String, Object?>) {
        chain.add(next);
      } else if (value == null) {
        break;
      } else {
        final created = <String, Object?>{};
        chain.last[path[i]] = created;
        chain.add(created);
      }
    }
    if (chain.length != path.length) continue;
    if (value == null) {
      chain.last.remove(path.last);
      for (var i = chain.length - 1; i > 0 && chain[i].isEmpty; i--) {
        chain[i - 1].remove(path[i - 1]);
      }
    } else {
      chain.last[path.last] = copy(value);
    }
  }
  return out;
}

void main() {
  late Map<String, Object?> doc;
  final changes = <List<Map<String, Object?>>>[];
  String? refuseWith;

  Future<void> show(WidgetTester tester, String toml) async {
    doc = decodeConfig(toml).data;
    changes.clear();
    refuseWith = null;
    // The page is long: every part of it is on screen.
    await tester.binding.setSurfaceSize(const Size(900, 3000));
    addTearDown(() => tester.binding.setSurfaceSize(null));
    await tester.pumpWidget(
      MaterialApp(
        home: Scaffold(
          body: SingleChildScrollView(
            child: KnowledgeSearchPanel(
              host: KbHost(
                offers: ([_]) async => null,
                test: (_) async => {'ok': false, 'why': 'not used'},
                readConfig: () async => doc,
                changeConfig: (ops) async {
                  if (refuseWith != null) return refuseWith;
                  changes.add(ops);
                  doc = applyConfigOps(doc, ops);
                  return null;
                },
              ),
            ),
          ),
        ),
      ),
    );
    await tester.pumpAndSettle();
  }

  Future<void> type(WidgetTester tester, String key, String text) async {
    await tester.enterText(find.byKey(Key('host-kb-$key')), text);
    await tester.pumpAndSettle();
  }

  bool canSave(WidgetTester tester) =>
      tester
          .widget<FilledButton>(find.byKey(const Key('host-kb-save')))
          .onPressed !=
      null;
  String note(WidgetTester tester) =>
      tester.widget<Text>(find.byKey(const Key('host-kb-note'))).data!;

  testWidgets(
    'what the file holds is shown, and nothing can be saved until something changes',
    (tester) async {
      await show(
        tester,
        '[host.kb.embedder]\nuse = "openai:work"\nmodel = "embed-1"\n',
      );
      String held(String key) => tester
          .widget<TextField>(find.byKey(Key('host-kb-$key')))
          .controller!
          .text;
      expect(held('embedder_use'), 'openai:work');
      expect(held('embedder_model'), 'embed-1');
      expect(held('ranker_model'), isEmpty);
      expect(held('server'), isEmpty);
      expect(canSave(tester), isFalse);
    },
  );

  testWidgets(
    'a server that is no http or https address cannot be saved and says why',
    (tester) async {
      await show(tester, '');
      await type(tester, 'server', 'ftp://host');
      expect(canSave(tester), isFalse);
      expect(note(tester), contains('http or https'));
      await type(tester, 'server', 'http://127.0.0.1:60570');
      expect(canSave(tester), isTrue);
      await type(tester, 'server', '');
      expect(canSave(tester), isFalse, reason: 'back to what the file holds');
    },
  );

  testWidgets(
    'a saved choice reaches canoa.cfg beside the keys the app does not edit',
    (tester) async {
      await show(
        tester,
        '[host.kb]\nchunk_bytes = 512\n[host.kb.embedder]\ndimensions = 256\n[sdk.other]\nprovider = "server"\naddress = "http://h"\n',
      );
      await type(tester, 'server', ' http://127.0.0.1:60570 ');
      await type(tester, 'embedder_model', 'embed-1');
      await type(tester, 'ranker_use', 'openai:work');
      await type(tester, 'ranker_model', 'qwen');
      await tester.tap(find.byKey(const Key('host-kb-save')));
      await tester.pumpAndSettle();
      final kb = (doc['host']! as Map)['kb']! as Map;
      expect(kb['chunk_bytes'], 512);
      expect(kb['embedder'], {'dimensions': 256, 'use': 'knowledge', 'model': 'embed-1'});
      expect(kb['ranker'], {'use': 'openai:work', 'model': 'qwen'});
      final sdk = doc['sdk']! as Map;
      expect(sdk['other'], {'provider': 'server', 'address': 'http://h'});
      expect(sdk['knowledge'], {'provider': 'server', 'address': 'http://127.0.0.1:60570', 'capabilities': ['embed', 'chat']});
      expect(note(tester), contains('Saved'));
      expect(
        canSave(tester),
        isFalse,
        reason: 'what is shown is what is saved',
      );

      // Clearing the ranker's model turns it off and leaves the rest.
      await type(tester, 'ranker_model', '');
      await tester.tap(find.byKey(const Key('host-kb-save')));
      await tester.pumpAndSettle();
      final kbAfter = (doc['host']! as Map)['kb']! as Map;
      expect(kbAfter.containsKey('ranker'), isFalse);
      expect(kbAfter['embedder'], {'dimensions': 256, 'use': 'knowledge', 'model': 'embed-1'});
    },
  );

  testWidgets(
    'a refusal from the host is shown and the settings stay unsaved',
    (tester) async {
      await show(tester, '');
      refuseWith = 'canoa.cfg is not right for it';
      await type(tester, 'embedder_model', 'embed-1');
      await tester.tap(find.byKey(const Key('host-kb-save')));
      await tester.pumpAndSettle();
      expect(changes, isEmpty);
      expect(note(tester), 'canoa.cfg is not right for it');
      expect(
        canSave(tester),
        isTrue,
        reason: 'the person may correct it and try again',
      );
    },
  );
}
