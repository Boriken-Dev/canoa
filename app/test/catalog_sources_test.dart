// Settings' Catalog sources page over a scripted host: each Store type's catalogs with where each comes from, how far it is trusted and
// what pins it; a default turned off and on with the one switch the Providers page uses, replaced by an entry of its label, restored,
// and a source added, each as one `store/catalog_set` call. Goldens are drawn in the test font; with CANOA_SAMPLES_DIR set the same
// scenes are written with real fonts for `ui/samples/canoa/`.
@Timeout(Duration(minutes: 3))
library;

import 'dart:io';

import 'package:canoa/config/catalog_specs.dart';
import 'package:canoa/settings/off_switch.dart';
import 'package:canoa/store/catalog_sources.dart';
import 'package:canoa/store/catalog_types.dart';
import 'package:material_ui/material_ui.dart';
import 'package:flutter_test/flutter_test.dart';

import 'fixtures/dialog_checks.dart';
import 'fixtures/scripted_catalogs.dart';
import 'fixtures/settings_fixture.dart';
import 'fixtures/store_fixtures.dart';
import 'fixtures/guatiao_fixture.dart';

CatalogSources _sources(ScriptedCatalogs host) => CatalogSources(host.call);

Finder _tile(String type, String label) => find.byKey(Key('catalog-source-$type-$label'));

void main() {
  setUpAll(() => goldenFileComparator = PlatformTolerant(Uri.file('${Directory.current.path}/test/catalog_sources_test.dart')));

  group('the controller', () {
    test('reads each type with the origin and pin of every catalog', () async {
      final host = ScriptedCatalogs()..table['whisper'] = {'mine': {'generator': 'whisper_hf', 'repo': 'me/models', 'pin': '9d8c7b6a5f4e3d2c1b0a99887766554433221100'}};
      final sources = _sources(host);
      await sources.load();
      expect(sources.types.map((type) => type.id), ['overlays', 'whisper']);
      final whisper = sources.types.last;
      expect(whisper.format, 'canoa.models/1');
      final acme = whisper.rows.first;
      expect((acme.label, acme.origin, acme.enabled, acme.pin, acme.trust, acme.from), ('acme', 'default', true, '5359861c', 'pinned', 'snapshot'));
      expect(acme.hasSnapshot, isTrue);
      final mine = whisper.rows.last;
      expect((mine.origin, mine.trust, mine.spec?.generator), ('added', 'pinned', 'whisper_hf'));
      expect(whisper.generators.map((each) => (each.id, each.generator)), [('models_listing', true), ('whisper_hf', true)]);
      expect(whisper.forms.map((each) => each.id), ['read', 'models_listing', 'whisper_hf'], reason: 'the document first, then the generators');
      expect(whisper.generators.first.schema['required'], ['source'], reason: 'a generator that reads a source asks for it first');
      expect(sources.types.first.format, isNull);
      expect(sources.types.first.rows.first.trust, isNull, reason: 'a type the host reads itself has no trust to say');
      sources.dispose();
    });

    test('a refusal is the host\'s words and leaves what was listed', () async {
      final host = ScriptedCatalogs(refuse: 'the label is not a name this host keeps a catalog under');
      final sources = _sources(host);
      await sources.load();
      expect(await sources.set('overlays', 'x y', 'a'), contains('not a name'));
      expect(sources.types, hasLength(2));
      sources.dispose();
    });
  });

  group('pinning a source to its commit', () {
    const gitScheme = {'scheme': 'git+https', 'grammar': 'git+https://host/owner/repo.git[!/path][?ref=REV]', 'resolves': true};
    const fileScheme = {'scheme': 'file', 'grammar': 'file:///path', 'resolves': false};
    const followed = 'git+https://example.org/o.git!/catalog.toml?ref=main';
    const fixed = 'git+https://example.org/o.git!/catalog.toml?ref=$resolvedCommit';

    ScriptedCatalogs host() => ScriptedCatalogs(schemes: [gitScheme, fileScheme])..table['overlays'] = {'team': followed};

    test('Pin to this commit writes ?ref=<commit> into the entry, and Follow the branch takes it out', () async {
      final scripted = host();
      final sources = _sources(scripted);
      await sources.load();
      final row = sources.types.first.rows.firstWhere((each) => each.label == 'team');
      expect(await sources.pin('overlays', 'team', row.spec!), isNull);
      expect(scripted.table['overlays']!['team'], fixed);
      expect(scripted.calls.where((call) => call.$1 == 'content/resolve').single.$2, {'uri': followed});

      final pinned = sources.types.first.rows.firstWhere((each) => each.label == 'team');
      expect(await sources.follow('overlays', 'team', pinned.spec!), isNull);
      expect(scripted.table['overlays']!['team'], followed, reason: 'the branch it followed is the one it follows again');
      sources.dispose();
    });

    test('a source that followed the default branch follows it again, and a refusal leaves the entry as it was', () async {
      final scripted = host()..table['overlays'] = {'team': 'git+https://example.org/o.git'};
      final sources = _sources(scripted);
      await sources.load();
      var spec = sources.types.first.rows.firstWhere((each) => each.label == 'team').spec!;
      expect(await sources.pin('overlays', 'team', spec), isNull);
      expect(scripted.table['overlays']!['team'], 'git+https://example.org/o.git?ref=$resolvedCommit');
      spec = sources.types.first.rows.firstWhere((each) => each.label == 'team').spec!;
      expect(await sources.follow('overlays', 'team', spec), isNull);
      expect(scripted.table['overlays']!['team'], 'git+https://example.org/o.git');

      scripted.refuse = 'the repository is not reachable';
      expect(await sources.pin('overlays', 'team', spec), contains('not reachable'));
      expect(scripted.table['overlays']!['team'], 'git+https://example.org/o.git');
      sources.dispose();
    });

    testWidgets('the tile offers the one that applies, and no button for a scheme with no revisions', (tester) async {
      final scripted = host()..table['overlays'] = {'team': followed, 'plain': 'file:///C:/overlays/catalog.toml'};
      final sources = _sources(scripted);
      await openSettings(tester, section: 'catalog_sources', size: const Size(1100, 1800), catalogSources: sources);
      await tester.pumpAndSettle();
      expect(find.byKey(const Key('catalog-pin-overlays-plain')), findsNothing, reason: 'a folder on this computer has no commit to resolve');
      expect(find.byKey(const Key('catalog-follow-overlays-team')), findsNothing);
      await tester.tap(find.byKey(const Key('catalog-pin-overlays-team')));
      await tester.pumpAndSettle();
      expect(scripted.table['overlays']!['team'], fixed);
      expect(find.byKey(const Key('catalog-pin-overlays-team')), findsNothing);
      await tester.tap(find.byKey(const Key('catalog-follow-overlays-team')));
      await tester.pumpAndSettle();
      expect(scripted.table['overlays']!['team'], followed);
      expect(find.byKey(const Key('catalog-pin-overlays-team')), findsOneWidget);
    });

    for (final width in [390.0, 1200.0]) {
      testForm('the catalog dialog at $width wide with text at 200% fits and asks before what is written is thrown away', (tester) async {
        final sources = _sources(host());
        await openSettings(tester, section: 'catalog_sources', size: const Size(1100, 1800), catalogSources: sources);
        await tester.pumpAndSettle();
        await checkFormDialog(
          tester,
          width: width,
          open: () => revealAndTap(tester, find.byKey(const Key('catalog-add-overlays'))),
          dialog: find.byKey(const Key('catalog-entry-dialog')),
          action: find.byKey(const Key('catalog-entry-save')),
          write: () => tester.enterText(find.byKey(const Key('catalog-entry-label')), 'extra'),
        );
      });
    }

    testForm('the Add form pins what was typed before it is saved, and follows the branch again', (tester) async {
      final scripted = host();
      final sources = _sources(scripted);
      await openSettings(tester, section: 'catalog_sources', size: const Size(1100, 1800), catalogSources: sources);
      await tester.pumpAndSettle();
      await tester.tap(find.byKey(const Key('catalog-add-overlays')));
      await tester.pumpAndSettle();
      expect(find.byKey(const Key('catalog-entry-pin-commit')), findsNothing, reason: 'nothing typed yet');
      await tester.enterText(find.byKey(const Key('catalog-entry-label')), 'extra');
      await tester.enterText(find.byKey(const Key('form-field-source')), 'git+https://example.org/e.git!/catalog.toml?ref=dev');
      await tester.pumpAndSettle();
      await tester.tap(find.byKey(const Key('catalog-entry-pin-commit')));
      await tester.pumpAndSettle();
      expect(tester.widget<TextField>(find.byKey(const Key('form-field-source'))).controller!.text, 'git+https://example.org/e.git!/catalog.toml?ref=$resolvedCommit');
      expect(find.byKey(const Key('catalog-entry-follow')), findsOneWidget);
      await tester.tap(find.byKey(const Key('catalog-entry-follow')));
      await tester.pumpAndSettle();
      expect(tester.widget<TextField>(find.byKey(const Key('form-field-source'))).controller!.text, 'git+https://example.org/e.git!/catalog.toml?ref=dev');
      await tester.tap(find.byKey(const Key('catalog-entry-pin-commit')));
      await tester.pumpAndSettle();
      await tester.tap(find.byKey(const Key('catalog-entry-save')));
      await tester.pumpAndSettle();
      expect(scripted.table['overlays']!['extra'], 'git+https://example.org/e.git!/catalog.toml?ref=$resolvedCommit');
    });
  });

  group('the page', () {
    Future<(ScriptedCatalogs, CatalogSources)> open(WidgetTester tester, {ScriptedCatalogs? scripted, Size size = const Size(1100, 1800)}) async {
      final host = scripted ?? ScriptedCatalogs();
      final sources = _sources(host);
      await openSettings(tester, section: 'catalog_sources', size: size, catalogSources: sources);
      await tester.pumpAndSettle();
      return (host, sources);
    }

    testWidgets('lists each type, its catalogs and their badges', (tester) async {
      await open(tester);
      expect(find.byKey(const Key('catalog-type-overlays')), findsOneWidget);
      expect(find.byKey(const Key('catalog-type-whisper')), findsOneWidget);
      expect(find.descendant(of: _tile('whisper', 'acme'), matching: find.text('default')), findsOneWidget);
      expect(find.descendant(of: _tile('whisper', 'acme'), matching: find.text('pinned')), findsOneWidget);
      expect(find.descendant(of: _tile('whisper', 'acme'), matching: find.textContaining('Pinned at 5359861c')), findsOneWidget);
      expect(find.descendant(of: _tile('whisper', 'acme'), matching: find.textContaining('Shipped copy')), findsOneWidget);
      expect(find.descendant(of: _tile('overlays', 'team'), matching: find.text('added')), findsOneWidget);
      expect(find.byKey(const Key('catalog-trust-overlays-team')), findsNothing, reason: 'the host reads overlays itself');
    });

    testWidgets('a default is turned off and on with the switch, as one store/catalog_set call each', (tester) async {
      final (host, _) = await open(tester);
      final switchKey = find.byKey(const Key('catalog-switch-whisper-acme'));
      expect(tester.widget<OffSwitch>(switchKey).on, isTrue);
      await tester.tap(find.descendant(of: switchKey, matching: find.byType(Switch)));
      await tester.pumpAndSettle();
      expect(host.calls.where((call) => call.$1 == 'store/catalog_set').last.$2, {'type': 'whisper', 'label': 'acme', 'entry': false});
      expect(tester.widget<OffSwitch>(switchKey).on, isFalse);
      expect(find.descendant(of: _tile('whisper', 'acme'), matching: find.byType(OffBadge)), findsOneWidget);
      expect(find.byKey(const Key('catalog-trust-whisper-acme')), findsNothing, reason: 'a source that is off is not read, so it says nothing of trust');

      await tester.tap(find.descendant(of: switchKey, matching: find.byType(Switch)));
      await tester.pumpAndSettle();
      expect(host.calls.where((call) => call.$1 == 'store/catalog_set').last.$2, {'type': 'whisper', 'label': 'acme', 'entry': null});
      expect(find.descendant(of: _tile('whisper', 'acme'), matching: find.byType(OffBadge)), findsNothing);
    });

    testWidgets('an entry another layer of canoa.cfg gives says where it is from and is turned off and on, not taken out', (tester) async {
      final host = ScriptedCatalogs()..lower['overlays'] = {'corp': 'https://corp.example/o.git@main#catalog.toml'};
      final sources = _sources(host);
      await sources.load();
      final row = sources.types.first.rows.firstWhere((each) => each.label == 'corp');
      expect((row.inherited, row.layer, row.origin), (true, 'the installed canoa.cfg', 'added'));
      sources.dispose();

      await open(tester, scripted: host);
      expect(find.descendant(of: _tile('overlays', 'corp'), matching: find.textContaining('From the installed canoa.cfg')), findsOneWidget);
      final switchKey = find.byKey(const Key('catalog-switch-overlays-corp'));
      expect(switchKey, findsOneWidget, reason: 'it can be turned off');
      expect(find.byKey(const Key('catalog-remove-overlays-corp')), findsNothing, reason: "the person's layer cannot take out what another layer gives");
      await tester.tap(find.descendant(of: switchKey, matching: find.byType(Switch)));
      await tester.pumpAndSettle();
      expect(host.calls.where((call) => call.$1 == 'store/catalog_set').last.$2, {'type': 'overlays', 'label': 'corp', 'entry': false});
      expect(find.descendant(of: _tile('overlays', 'corp'), matching: find.byType(OffBadge)), findsOneWidget);
      await tester.tap(find.descendant(of: switchKey, matching: find.byType(Switch)));
      await tester.pumpAndSettle();
      expect(host.calls.where((call) => call.$1 == 'store/catalog_set').last.$2, {'type': 'overlays', 'label': 'corp', 'entry': null});
      expect(find.descendant(of: _tile('overlays', 'corp'), matching: find.byType(OffBadge)), findsNothing);
    });

    testForm('a default is replaced by an entry of its label, drawn replaced, and restored', (tester) async {
      final (host, _) = await open(tester);
      await tester.tap(find.byKey(const Key('catalog-replace-whisper-acme')));
      await tester.pumpAndSettle();
      expect(find.byKey(const Key('catalog-entry-dialog')), findsOneWidget);
      expect(tester.widget<TextField>(find.byKey(const Key('catalog-entry-label'))).readOnly, isTrue, reason: 'it replaces the one that has the label');
      await tester.enterText(find.byKey(const Key('form-field-repo')), 'myorg/whisper.cpp-models');
      await tester.enterText(find.byKey(const Key('catalog-entry-pin')), '0f3c9d1a5b7e2c4d6f8091a2b3c4d5e6f7a8b9c0');
      await tester.tap(find.byKey(const Key('catalog-entry-save')));
      await tester.pumpAndSettle();
      expect(host.calls.where((call) => call.$1 == 'store/catalog_set').last.$2, {
        'type': 'whisper',
        'label': 'acme',
        'entry': {'generator': 'whisper_hf', 'repo': 'myorg/whisper.cpp-models', 'pin': '0f3c9d1a5b7e2c4d6f8091a2b3c4d5e6f7a8b9c0'},
      });
      expect(find.byKey(const Key('catalog-entry-dialog')), findsNothing);
      expect(find.descendant(of: _tile('whisper', 'acme'), matching: find.text('replaced')), findsOneWidget);
      expect(find.byKey(const Key('catalog-switch-whisper-acme')), findsNothing, reason: 'an entry is taken out, not switched off');

      await tester.tap(find.byKey(const Key('catalog-remove-whisper-acme')));
      await tester.pumpAndSettle();
      await tester.tap(find.byKey(const Key('catalog-remove-confirm-acme')));
      await tester.pumpAndSettle();
      expect(host.calls.where((call) => call.$1 == 'store/catalog_set').last.$2, {'type': 'whisper', 'label': 'acme', 'entry': null});
      expect(find.descendant(of: _tile('whisper', 'acme'), matching: find.text('default')), findsOneWidget);
    });

    testForm('a source is added: a bare address is a string, a pin makes it a table', (tester) async {
      final (host, _) = await open(tester);
      await tester.tap(find.byKey(const Key('catalog-add-overlays')));
      await tester.pumpAndSettle();
      await tester.enterText(find.byKey(const Key('catalog-entry-label')), 'extra');
      await tester.enterText(find.byKey(const Key('form-field-source')), 'git+https://example.org/e.git!/catalog.toml?ref=main');
      await tester.tap(find.byKey(const Key('catalog-entry-save')));
      await tester.pumpAndSettle();
      expect(host.calls.where((call) => call.$1 == 'store/catalog_set').last.$2['entry'], 'git+https://example.org/e.git!/catalog.toml?ref=main');
      expect(_tile('overlays', 'extra'), findsOneWidget);

      await tester.tap(find.byKey(const Key('catalog-add-whisper')));
      await tester.pumpAndSettle();
      expect(find.byKey(const Key('catalog-entry-trusted')), findsNothing, reason: 'a file with no checksum needs no say');
      await tester.enterText(find.byKey(const Key('catalog-entry-label')), 'mine');
      await tester.tap(find.byKey(const Key('catalog-entry-provider')));
      await tester.pumpAndSettle();
      await tester.tap(find.textContaining('A Hugging Face repository').last);
      await tester.pumpAndSettle();
      await tester.enterText(find.byKey(const Key('form-field-repo')), 'me/models');
      await tester.enterText(find.byKey(const Key('catalog-entry-pin')), '9d8c7b6a5f4e3d2c1b0a99887766554433221100');
      await tester.pumpAndSettle();
      await tester.tap(find.byKey(const Key('catalog-entry-save')));
      await tester.pumpAndSettle();
      final entry = host.calls.where((call) => call.$1 == 'store/catalog_set').last.$2['entry']! as Map;
      expect(entry['pin'], '9d8c7b6a5f4e3d2c1b0a99887766554433221100');
      expect(find.descendant(of: _tile('whisper', 'mine'), matching: find.text('pinned')), findsOneWidget);
      expect(find.byKey(const Key('catalog-trust-whisper-mine')), findsOneWidget);
    });

    testForm('a path typed for a catalog is written as a file URI, and a type with its own grammar keeps what was typed', (tester) async {
      final (host, _) = await open(tester);
      await tester.tap(find.byKey(const Key('catalog-add-whisper')));
      await tester.pumpAndSettle();
      await tester.enterText(find.byKey(const Key('catalog-entry-label')), 'local');
      await tester.enterText(find.byKey(const Key('form-field-source')), r'D:\models\whisper list.json');
      await tester.tap(find.byKey(const Key('catalog-entry-save')));
      await tester.pumpAndSettle();
      expect(host.calls.where((call) => call.$1 == 'store/catalog_set').last.$2['entry'], 'file:///D:/models/whisper%20list.json');

      await tester.tap(find.byKey(const Key('catalog-add-overlays')));
      await tester.pumpAndSettle();
      await tester.enterText(find.byKey(const Key('catalog-entry-label')), 'plain');
      await tester.enterText(find.byKey(const Key('form-field-source')), 'owner/repo');
      await tester.tap(find.byKey(const Key('catalog-entry-save')));
      await tester.pumpAndSettle();
      expect(host.calls.where((call) => call.$1 == 'store/catalog_set').last.$2['entry'], 'git+https://github.com/owner/repo.git');
    });

    testForm('a catalog is made by a generator: its source is written as a URI beside the generator and its own fields', (tester) async {
      final (host, _) = await open(tester);
      await tester.tap(find.byKey(const Key('catalog-add-whisper')));
      await tester.pumpAndSettle();
      await tester.enterText(find.byKey(const Key('catalog-entry-label')), 'made');
      await tester.tap(find.byKey(const Key('catalog-entry-provider')));
      await tester.pumpAndSettle();
      await tester.tap(find.textContaining('A generated list of models').last);
      await tester.pumpAndSettle();
      await tester.enterText(find.byKey(const Key('form-field-source')), 'https://github.com/o/r/tree/main/models');
      await tester.enterText(find.byKey(const Key('form-field-include')), 'ggml*');
      await tester.tap(find.byKey(const Key('catalog-entry-save')));
      await tester.pumpAndSettle();
      expect(host.calls.where((call) => call.$1 == 'store/catalog_set').last.$2['entry'], {
        'generator': 'models_listing',
        'source': 'git+https://github.com/o/r.git!/models?ref=main',
        'include': 'ggml*',
      });
      expect(find.descendant(of: _tile('whisper', 'made'), matching: find.textContaining('git+https://github.com/o/r.git!/models?ref=main')), findsOneWidget);

    });

    testForm('what the host refuses is said in the dialog and the dialog stays open', (tester) async {
      final (_, _) = await open(tester, scripted: ScriptedCatalogs(refuse: 'the label is not a name this host keeps a catalog under'));
      await tester.tap(find.byKey(const Key('catalog-add-overlays')));
      await tester.pumpAndSettle();
      await tester.enterText(find.byKey(const Key('catalog-entry-label')), 'a b');
      await tester.enterText(find.byKey(const Key('form-field-source')), 'owner/repo');
      await tester.tap(find.byKey(const Key('catalog-entry-save')));
      await tester.pumpAndSettle();
      expect(find.byKey(const Key('catalog-entry-dialog')), findsOneWidget);
      expect(find.textContaining('not a name this host keeps'), findsOneWidget);
    });

    testWidgets('when it was read is drawn from what the host kept', (tester) async {
      final host = ScriptedCatalogs();
      final sources = _sources(host);
      await sources.load();
      final at = DateTime(2026, 6, 15, 9, 5).millisecondsSinceEpoch;
      final row = CatalogRow(label: 'read-one', spec: CatalogSpec.read('x'), origin: 'added', trust: 'pinned', fetched: at, from: 'cache');
      final type = CatalogType(id: 'whisper', title: 'Whisper', words: const CatalogWords(noun: 'source', plural: 'sources', lists: 'models'), format: 'canoa.models/1', rows: [row]);
      await tester.pumpWidget(MaterialApp(home: Scaffold(body: _Shown(sources: _Fixed([type])))));
      await tester.pumpAndSettle();
      expect(find.textContaining('Read 2026-06-15 09:05'), findsOneWidget);
      expect(find.text('pinned'), findsOneWidget);
    });
  });

  for (final (label, size) in [('desktop', const Size(1280, 900)), ('phone', const Size(390, 900))]) {
    testWidgets('golden at $label width', (tester) async {
      final host = ScriptedCatalogs()
        ..table['whisper'] = {
          'mine': {'generator': 'whisper_hf', 'repo': 'me/models', 'pin': '9d8c7b6a5f4e3d2c1b0a99887766554433221100'},
          'mirror': {'generator': 'whisper_hf', 'repo': 'corp/whisper-mirror'},
        }
        ..table['overlays'] = {'boriken': false, 'team': 'git+https://example.org/o.git!/catalog.toml?ref=main'};
      final sources = _sources(host);
      await openSettings(tester, section: 'catalog_sources', size: size, catalogSources: sources);
      await tester.pumpAndSettle();
      expect(tester.takeException(), isNull);
      await expectLater(find.byType(MaterialApp), matchesGoldenFile('goldens/catalog_sources_$label.png'));
    });
  }
}

/// A [CatalogSources] that holds the types a test gives it.
final class _Fixed extends CatalogSources {
  _Fixed(this._held) : super((method, params) async => {'types': const []});

  final List<CatalogType> _held;

  @override
  List<CatalogType> get types => _held;

  @override
  bool get loaded => true;
}

class _Shown extends StatelessWidget {
  const _Shown({required this.sources});

  final CatalogSources sources;

  @override
  Widget build(BuildContext context) => CatalogSourcesSection(sources: sources);
}
