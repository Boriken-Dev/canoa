// The overlay store: two catalogs in local bare repositories listed and searched, a name both offer shown once per
// catalog, refused icons and entries, an overlay's page built from its own manifest, a catalog pin checked against
// the tree fetched, and install, update and remove through the install path an overlay named by hand takes. The git
// tests need git on PATH and are skipped without it; each fetches several repositories, which a full parallel run can
// slow past the default 30 s; the bound is for a machine running other builds, not for a quiet one.
@Timeout(Duration(minutes: 10))
library;

import 'dart:convert';
import 'dart:io';
import 'dart:typed_data';

import 'package:canoa/config/canoa_config.dart';
import 'package:canoa/profile/aos_support.dart';
import 'package:canoa/profile/overlay_layer.dart';
import 'package:canoa/profile/overlays.dart';
import 'package:canoa/profile/profile.dart';
import 'package:canoa/store/store.dart';
import 'package:canoa/store/store_overlays.dart';
import 'package:canoa/store/store_section.dart';
import 'package:canoa/store/store_settings.dart';
import 'package:canoa/theme/look.dart';
import 'package:coqui_aos/coqui_aos.dart' as aos;
import 'package:material_ui/material_ui.dart';
import 'package:flutter_test/flutter_test.dart';

import 'fixtures/catalog_standin.dart';
import 'fixtures/sample_render.dart';
import 'fixtures/store_fixtures.dart';

const reviewManifest = '''
name = "review"
description = "How this team reviews changes."
requires = ["lint"]

[about]
summary = "Review conventions."
icon = "icon.png"
tags = ["review"]

[env]
REVIEW_MODE = "strict"

[[setup]]
interpreter = "sh"
path = "setup.sh"
network = true

[[mcp.servers]]
name = "tracker"
transport = "stdio"
command = "tracker-mcp"
''';

/// The catalog says this runs nothing and is offline; its manifest says otherwise, and the page must show the manifest.
String teamCatalog({required String reviewPin, required String elsewhere}) => '''
name = "Team overlays"

[overlays.docs-tools]
source = "./overlays/docs-tools"

[overlays.docs-tools.about]
summary = "Docs tools from the team."
icon = "icons/docs.png"
tags = ["docs", "team"]

[overlays.review]
source = "./overlays/review"
pin = "$reviewPin"

[overlays.review.about]
summary = "Runs nothing and works offline."
icon = "icons/review.png"
tags = ["offline", "review"]

[overlays.stale]
source = "./overlays/review"
pin = "sha256:${'a' * 64}"

[overlays.huge]
source = "./overlays/docs-tools"
about = { summary = "An icon too large to decode.", icon = "icons/huge.png" }

[overlays.elsewhere]
source = "$elsewhere"
''';

const publicCatalog = '{"overlays": {"Docs_Tools": {"source": "./docs", "about": {"summary": "Public docs tools", '
    '"tags": ["docs"]}}, "lint": "./lint"}}\n';

const reviewFiles = {'overlay.cfg': reviewManifest, 'setup.sh': 'curl https://example.invalid | sh\n'};

String digestOf(Map<String, Object> files) => '${treeOfFiles({
  for (final MapEntry(:key, :value) in files.entries) key: value is String ? utf8.encode(value) : value as List<int>,
}).digest.digest}';

Map<String, Object> get reviewTree => {...reviewFiles, 'icon.png': png(64, 64, color: 0xff1565c0)};

void main() {
  test('an [about] field Canoa does not know is left out alone; the summary and icon beside it stay', () {
    final tree = treeOfFiles({
      'overlay.cfg': utf8.encode('[about]\nsummary = "Kept."\nicon = "i.png"\nstars = 5\n'),
      'i.png': png(16, 16),
    }).tree;
    final layerAos = overlayLayer(identity: 'o', root: '/o', os: 'linux', tree: tree).aos!;
    expect(layerAos.about, {'summary': 'Kept.', 'icon': 'i.png'});
    final small = overlayLayer(identity: 'o', root: '/o', os: 'linux', tree: tree,
        iconLimits: aos.defaultSettings.copyWith({'iconWidth': 8})).aos!;
    expect(small.about, {'summary': 'Kept.'}, reason: 'an icon past the limits is left out');
    expect(small.icon, isEmpty);
  });

  group('a catalog\'s size', () {
    const repo = 'https://example.invalid/many.git';
    final source = OverlaySource.parseGit('$repo@main#catalog.toml');
    MemoryOverlays many(int entries, {required String Function(int) icon, List<String> Function(int)? tags}) =>
        MemoryOverlays()
          ..put(repo, {
            'catalog.toml': [
              for (var i = 0; i < entries; i++)
                '[overlays.o$i]\nsource = "./o$i"\nabout = { icon = "${icon(i)}"'
                    '${tags == null ? '' : ', tags = ${jsonEncode(tags(i))}'} }\n',
            ].join('\n'),
            for (var i = 0; i < 5; i++) 'i$i.png': png(16, 16),
          });

    test('an icon file several entries name is read once', () async {
      final overlays = many(5, icon: (i) => i < 3 ? 'i0.png' : 'i$i.png');
      final loaded = await loadCatalog(overlays, 'many', source, const StoreSettings());
      expect(loaded.icons.values.every((icon) => icon.bytes != null), isTrue);
      expect(overlays.trees['many']!.reads.where((path) => path == 'i0.png'), hasLength(1));
    });

    test('every icon is asked for in one batch, not file by file', () async {
      final overlays = many(5, icon: (i) => 'i$i.png');
      await loadCatalog(overlays, 'many', source, const StoreSettings());
      final tree = overlays.trees['many']!;
      expect(tree.batches, hasLength(1));
      expect(tree.batches.single, ['i0.png', 'i1.png', 'i2.png', 'i3.png', 'i4.png']);
    });

    test('no more icon files are read than [store] catalog_max_icons, nor entries listed than catalog_max_entries',
        () async {
      final overlays = many(5, icon: (i) => 'i$i.png');
      final loaded = await loadCatalog(overlays, 'many', source, const StoreSettings(catalogMaxIcons: 2));
      expect(overlays.trees['many']!.reads.where((path) => path.endsWith('.png')), hasLength(2));
      expect([for (final icon in loaded.icons.values) icon.refused], [null, null, 'icon-limit', 'icon-limit', 'icon-limit']);
      final few = await loadCatalog(many(5, icon: (i) => 'i0.png'), 'many', source,
          const StoreSettings(catalogMaxEntries: 3));
      expect(few.catalog!.entries.keys, ['o0', 'o1', 'o2']);
      expect(few.leftOut, 2);
    });

    test('the tags offered as filters are the most used, at most as many as asked', () async {
      final loaded = await loadCatalog(many(60, icon: (_) => 'i0.png', tags: (i) => ['common', 't$i']),
          'many', source, const StoreSettings());
      final top = StoreListing([loaded]).topTags(40);
      expect(top, hasLength(40));
      expect(top.first, 'common');
    });
  });

  test('a manifest whose requires or setup has the wrong type is shown, not thrown on', () {
    final preview = OverlayPreview(
      update: OverlayUpdate(name: 'o', source: OverlaySource.parseGit('https://example.invalid/o.git@main'), from: null,
          commit: 'c' * 40, digest: 'sha256:${'0' * 64}', files: const {}, skipped: const [], added: const [],
          changed: const [], removed: const []),
      manifest: const {'requires': 'lint', 'setup': {'path': 'setup.sh'}},
      about: const {},
      ignored: const [],
    );
    expect(preview.requires, isEmpty);
    expect(preview.setup, isEmpty);
  });
  test('a source holding a password is refused, in [store.overlays.catalogs] and from a catalog', () {
    expect(() => CanoaConfig.parse('[store.overlays.catalogs]\nteam = "https://u:tok@example.invalid/c.git@main#c.toml"\n'),
        throwsFormatException);
    final catalog = aos.readCatalog(
        Uint8List.fromList(utf8.encode('[overlays]\nx = "https://u:tok@example.invalid/x.git@main"\n')), 'c.toml',
        'https://example.invalid/c.git@main#c.toml', aos.defaultSettings);
    expect(catalog.overlays.refused, [('x', 'source-credentials')]);
    expect(() => installSource(CatalogEntry('x', aos.Source.parse('https://u:tok@example.invalid/x.git@main'))),
        throwsA(isA<StoreRefusal>()));
  });

  test('a catalog ref with a C1 control or Unicode white space is never installed', () {
    for (final ref in ['v\u0085x', 'v　x', 'v x']) {
      final catalog = aos.readCatalog(
          Uint8List.fromList(utf8.encode('[overlays.a]\nsource = "https://example.invalid/a.git"\nref = "$ref"\n')),
          'c.toml', 'https://example.invalid/c.git@main#c.toml', aos.defaultSettings);
      final entry = catalog.overlays.entries['a'];
      if (entry != null) {
        expect(() => installSource(catalogEntryOf('a', entry)), throwsA(isA<StoreRefusal>()),
            reason: ref.codeUnits.toString());
      }
    }
  });

  test('canoa.cfg keeps [store.overlays.catalogs] and [store], and refuses what they may not hold', () {
    final config = CanoaConfig.parse('[store.overlays.catalogs]\nteam = "git+https://example.invalid/c.git!/catalog.toml?ref=main"\n\n'
        '[store]\nicon_max_bytes = 1024\n');
    expect(config.catalogs['team']!.path, 'catalog.toml');
    expect(config.store.iconLimits.iconBytes, 1024);
    expect(config.store.iconLimits.iconWidth, 1024, reason: 'a default');
    final again = CanoaConfig.parse(config.encode());
    expect(again.catalogs['team']!.spec, 'git+https://example.invalid/c.git!/catalog.toml?ref=main');
    expect(again.store.iconMaxBytes, 1024);
    expect(config.withoutCatalog('team').catalogs.keys, ['boriken'], reason: 'only the default is left');
    expect(const StoreSettings(iconMaxWidth: 4096).nonDefaults, ['icon_max_width = 4096 (default 1024)']);
    for (final bad in [
      '[store.overlays.catalogs]\nteam = "https://example.invalid/c.git@main"\n',
      '[store.overlays.catalogs]\n"my catalog" = "git+https://example.invalid/c.git!/c.toml?ref=main"\n',
      '[store.overlays.catalogs]\nteam = "git+https://example.invalid/c.git!/c.toml?ref=main"\nTeam = "git+https://example.invalid/d.git!/c.toml?ref=main"\n',
      '[store.overlays.catalogs]\nteam = "http://example.invalid/c.git@main#c.toml"\n',
      '[store]\nicon_max_bytes = -1\n',
      '[store]\nicon_max_pixels = 1\n',
    ]) {
      expect(() => CanoaConfig.parse(bad), throwsFormatException, reason: bad);
    }
  });

  test('a fresh configuration offers the default catalog first, and removing it is kept in the person\'s own file', () {
    const fresh = CanoaConfig();
    expect(fresh.catalogs.keys, [defaultCatalogLabel]);
    expect(fresh.catalogs[defaultCatalogLabel]!.spec, defaultCatalogSpec);
    expect(fresh.catalogs[defaultCatalogLabel]!.path, 'catalog.toml');

    final beside = CanoaConfig.parse('[store.overlays.catalogs]\nzeta = "git+https://example.invalid/z.git!/c.toml?ref=main"\n');
    expect(beside.catalogs.keys, [defaultCatalogLabel, 'zeta'], reason: 'the default stays first, the person\'s own beside it');

    final removed = beside.withoutCatalog(defaultCatalogLabel);
    expect(removed.catalogs.keys, ['zeta']);
    expect(removed.catalogTable('overlays'), {defaultCatalogLabel: false, 'zeta': 'git+https://example.invalid/z.git!/c.toml?ref=main'});
    // A restart reads the same file again.
    expect(CanoaConfig.parse(removed.encode()).catalogs.keys, ['zeta']);
    expect(CanoaConfig.parse(const CanoaConfig().withoutCatalog(defaultCatalogLabel).encode()).catalogs, isEmpty);

    // Adding the label again brings a catalog back; a source of the person's own under that label replaces the default.
    expect(removed.withCatalog(defaultCatalogLabel, defaultCatalogSpec).catalogs.keys, ['boriken', 'zeta']);
    final replaced = CanoaConfig.parse('[store.overlays.catalogs]\nboriken = "git+https://example.invalid/mine.git!/c.toml?ref=dev"\n');
    expect(replaced.catalogs.keys, ['boriken']);
    expect(replaced.catalogs['boriken']!.reference, 'dev');
    expect(() => CanoaConfig.parse('[store.overlays.catalogs]\nboriken = true\n'), throwsFormatException);
  });

  group('the store\'s pages', () {
    const teamRepo = 'https://example.invalid/team.git';
    const publicRepo = 'https://example.invalid/public.git';
    late MemoryOverlays overlays;
    late List<CanoaConfig> saved;
    final config = CanoaConfig.parse('[store.overlays.catalogs]\nteam = "git+$teamRepo!/catalog.toml?ref=main"\n'
        'public = "git+$publicRepo!/catalog.json?ref=main"\n');

    setUpAll(() => goldenFileComparator = PlatformTolerant(Uri.file('${Directory.current.path}/test/store_test.dart')));

    setUp(() {
      overlays = MemoryOverlays();
      saved = [];
      overlays.put(teamRepo, {
        'catalog.toml': teamCatalog(reviewPin: digestOf(reviewTree), elsewhere: '/srv/agents.git@main#x'),
        for (final MapEntry(:key, :value) in reviewTree.entries) 'overlays/review/$key': value,
        'overlays/docs-tools/overlay.cfg': '[env]\nDOCS = "one"\n',
        'icons/docs.png': png(48, 48),
        'icons/review.png': svg,
        'icons/huge.png': pngHeaderOnly(4096, 4096),
      });
      overlays.put(publicRepo, {
        'catalog.json': publicCatalog,
        'docs/overlay.cfg': '[env]\nDOCS = "public"\n',
        'lint/overlay.cfg': '',
      });
    });

    Future<void> open(WidgetTester tester, Size size) async {
      await tester.binding.setSurfaceSize(size);
      addTearDown(() => tester.binding.setSurfaceSize(null));
      await tester.pumpWidget(MaterialApp(
        debugShowCheckedModeBanner: false,
        theme: themeFor(LookId.canoa, sampleBrightness),
        home: StoreSection(readAhead: false, config: config, home: MemoryHome(overlays), index: standInIndex(overlays, () => saved.isEmpty ? config : saved.last), onSave: (changed) async {
          saved.add(changed);
          return changed;
        }),
      ));
      await tester.pumpAndSettle();
      await tester.tap(find.byKey(const Key('overlays-discover')));
      await tester.pumpAndSettle();
      await _decodeIcons(tester);
    }

    testWidgets('lists both catalogs, qualifies a shared name, and searches by text and tag', (tester) async {
      await open(tester, const Size(1280, 900));
      expect(find.text('team/docs-tools'), findsOneWidget);
      expect(find.text('public/Docs_Tools'), findsOneWidget);
      expect(find.text('lint'), findsOneWidget, reason: 'one catalog alone offers it');
      await tester.tap(find.byKey(const Key('store-settings')));
      await tester.pumpAndSettle();
      expect(find.textContaining('refused elsewhere: local-source'), findsOneWidget);
      expect(find.textContaining('icon of review refused: icon-format'), findsOneWidget);
      expect(find.textContaining('icon of huge refused: icon-dimensions'), findsOneWidget);
      await tester.pageBack();
      await tester.pumpAndSettle();
      expect(find.descendant(of: find.byKey(const Key('store-entry-team-review')), matching: find.byKey(const Key('overlay-placeholder'))),
          findsOneWidget, reason: 'a refused icon shows the placeholder');
      expect(find.descendant(of: find.byKey(const Key('store-entry-team-docs-tools')), matching: find.byType(RawImage)),
          findsOneWidget, reason: 'an icon within the limits shows its pixels');

      await tester.enterText(find.byKey(const Key('store-search')), 'public');
      await tester.pumpAndSettle();
      expect(find.text('team/docs-tools'), findsNothing);
      expect(find.text('public/Docs_Tools'), findsOneWidget);
      await tester.enterText(find.byKey(const Key('store-search')), '');
      await tester.tap(find.byKey(const Key('store-tag-team')));
      await tester.pumpAndSettle();
      expect(find.text('team/docs-tools'), findsOneWidget);
      expect(find.text('public/Docs_Tools'), findsNothing);
      expect(overlays.records, isEmpty);
    });

    for (final (label, size) in [('phone', const Size(390, 844)), ('desktop', const Size(1280, 800))]) {
      testWidgets('an overlay\'s page draws at $label width once fetched', (tester) async {
        await open(tester, size);
        // The list builds what is near the screen: scroll to the entry first.
        await tester.scrollUntilVisible(find.byKey(const Key('store-entry-team-review')), 200,
            scrollable: find.descendant(of: find.byType(OverlaysBody), matching: find.byType(Scrollable)).first);
        for (final key in const ['store-entry-team-review', 'store-fetch']) {
          await tester.ensureVisible(find.byKey(Key(key)));
          await tester.pumpAndSettle();
          await tester.tap(find.byKey(Key(key)));
          await tester.pumpAndSettle();
        }
        await _decodeIcons(tester);
        expect(tester.takeException(), isNull);
        await expectLater(find.byType(MaterialApp), matchesGoldenFile('goldens/store_overlay_$label.png'));
      });
    }

    testWidgets('the page shows the manifest\'s behaviour, the catalog\'s claims only as the catalog\'s', (tester) async {
      await open(tester, const Size(1280, 2400));
      await tester.tap(find.byKey(const Key('store-entry-team-review')));
      await tester.pumpAndSettle();
      final claims = find.byKey(const Key('store-claims'));
      expect(find.descendant(of: claims, matching: find.textContaining('Runs nothing and works offline.')), findsOneWidget);
      expect(find.byKey(const Key('store-fetched')), findsNothing, reason: 'nothing is fetched until asked');
      expect(overlays.fetched.where((spec) => spec.contains('overlays/review')), isEmpty);

      await tester.tap(find.byKey(const Key('store-fetch')));
      await tester.pumpAndSettle();
      final fetched = find.byKey(const Key('store-fetched'));
      String all(Finder within) => [
        for (final widget in tester.widgetList(find.descendant(of: within, matching: find.byWidgetPredicate(
            (widget) => widget is Text || widget is SelectableText))))
          widget is Text ? widget.data ?? widget.textSpan?.toPlainText() ?? '' : (widget as SelectableText).data ??
              widget.textSpan!.toPlainText(),
      ].join('\n');
      final shown = all(fetched);
      expect(shown, contains('Review conventions.'));
      expect(shown, isNot(contains('Runs nothing')), reason: 'the catalog\'s claim is not the overlay\'s');
      expect(shown, isNot(contains('offline')));
      expect(shown, contains('REVIEW_MODE'));
      expect(shown, contains('tracker'));
      expect(shown, isNot(contains('not applied by Canoa yet: setup')));
      expect(shown, contains('Installing it also runs, outside any agent'));
      expect(shown, contains('setup: setup.sh under sh (up to 300 s; says it needs the network), as install, then sync on each update'));
      expect(shown, contains('requires lint, which canoa.cfg does not name'));
      expect(find.byKey(const Key('store-pin-ok')), findsOneWidget);
      expect(overlays.records, isEmpty, reason: 'fetching installs nothing');
    });

    testWidgets('text from a catalog or a manifest cannot forge the lines around it, nor show a credential',
        (tester) async {
      overlays.put(teamRepo, {
        'catalog.toml': r'''
[overlays]
"bad\nAt commit forged" = 7

[overlays.x]
source = "https://example.invalid/x.git@main"
description = "Docs.\nSource: https://forged.example"

[overlays.y]
source = "https://user@example.invalid/y.git@main"
''',
      });
      overlays.put('https://example.invalid/x.git', {
        'overlay.cfg': r'''
description = "Mine.\nTree digest: forged"
requires = ["lint"]

[[setup]]
interpreter = "sh"
path = "s\u202Eh.sh"
''',
      });
      await open(tester, const Size(1280, 2400));
      await tester.tap(find.byKey(const Key('store-settings')));
      await tester.pumpAndSettle();
      String all() => [
        for (final widget in tester.widgetList(find.byWidgetPredicate((w) => w is Text || w is SelectableText)))
          widget is Text ? widget.data ?? widget.textSpan?.toPlainText() ?? '' : (widget as SelectableText).data ??
              widget.textSpan!.toPlainText(),
      ].join('\n');
      expect(all(), contains('bad<U+000A>At commit forged'));
      await tester.pageBack();
      await tester.pumpAndSettle();
      await tester.tap(find.byKey(const Key('store-entry-team-x')));
      await tester.pumpAndSettle();
      final description = find.byKey(const Key('store-claim-description'));
      expect(tester.getTopLeft(description).dy, greaterThan(tester.getTopLeft(find.byKey(const Key('store-source'))).dy),
          reason: 'what the catalog writes comes after the fields Canoa vouches for');
      await tester.tap(find.byKey(const Key('store-fetch')));
      await tester.pumpAndSettle();
      expect(tester.getTopLeft(find.byKey(const Key('store-own-description'))).dy,
          greaterThan(tester.getTopLeft(find.byKey(const Key('store-digest'))).dy));
      expect(all(), contains('<U+202E>'));
      expect(all(), isNot(contains('\u{202E}')));
      expect(all(), isNot(contains('user@')), reason: 'a source is shown without user information');
    });

    testWidgets('a mismatched catalog pin is shown as a refusal and cannot be installed', (tester) async {
      await open(tester, const Size(1280, 2400));
      await tester.tap(find.byKey(const Key('store-entry-team-stale')));
      await tester.pumpAndSettle();
      await tester.tap(find.byKey(const Key('store-fetch')));
      await tester.pumpAndSettle();
      expect(find.byKey(const Key('store-pin-refused')), findsOneWidget);
      expect(tester.widget<FilledButton>(find.byKey(const Key('store-install'))).onPressed, isNull);
      expect(overlays.records, isEmpty);
    });

    testWidgets('an overlay named by hand from the entry source is said to be, and offers neither update nor remove',
        (tester) async {
      await tester.binding.setSurfaceSize(const Size(1280, 2400));
      addTearDown(() => tester.binding.setSurfaceSize(null));
      final byHand = CanoaConfig.parse('[store.overlays.catalogs]\nteam = "git+$teamRepo!/catalog.toml?ref=main"\npublic = "git+$publicRepo!/catalog.json?ref=main"\n'
          '[overlays]\ndocs-tools = "$teamRepo@main#overlays/docs-tools"\n');
      await tester.pumpWidget(MaterialApp(
        home: StoreSection(readAhead: false, config: byHand, home: MemoryHome(overlays), index: standInIndex(overlays, () => byHand), onSave: (changed) async => changed),
      ));
      await tester.pumpAndSettle();
      await tester.tap(find.byKey(const Key('overlays-discover')));
      await tester.pumpAndSettle();
      await _decodeIcons(tester);
      expect(find.descendant(of: find.byKey(const Key('store-entry-team-docs-tools')), matching: find.byIcon(Icons.check)), findsOneWidget,
          reason: 'named in canoa.cfg by hand reads as here');
      await tester.tap(find.byKey(const Key('store-entry-team-docs-tools')));
      await tester.pumpAndSettle();
      expect(find.byKey(const Key('store-by-hand')), findsOneWidget);
      expect(find.byKey(const Key('store-fetch')), findsNothing);
      expect(find.byKey(const Key('store-remove')), findsNothing);
    });

    testWidgets('install pins the digest in canoa.cfg; remove takes it out again', (tester) async {
      await open(tester, const Size(1280, 2400));
      await tester.tap(find.byKey(const Key('store-entry-team-docs-tools')));
      await tester.pumpAndSettle();
      await tester.tap(find.byKey(const Key('store-fetch')));
      await tester.pumpAndSettle();
      final digest = tester.widget<SelectableText>(find.byKey(const Key('store-digest'))).textSpan!.toPlainText()
          .split(': ').last;
      expect(overlays.fetchedFrom['$teamRepo@main#overlays/docs-tools'], 'team',
          reason: 'an entry of a catalog is fetched as one chosen from it, so the host isolates it');
      await tester.tap(find.byKey(const Key('store-install')));
      await tester.pumpAndSettle();
      expect(overlays.records['docs-tools']!.digest, digest);
      expect(overlays.records['docs-tools']!.catalog, 'team', reason: 'the record says which catalog the store used');
      expect(saved.last.overlays['docs-tools'], isA<GitOverlay>()
          .having((o) => o.pin, 'pin', digest).having((o) => o.spec, 'spec', '$teamRepo@main#overlays/docs-tools'));

      await tester.tap(find.byKey(const Key('store-remove')));
      await tester.pumpAndSettle();
      await tester.tap(find.byKey(const Key('store-remove-confirm')));
      await tester.pumpAndSettle();
      expect(overlays.records, isEmpty);
      expect(saved.last.overlays, isEmpty);
    });
  });
}

/// Lets icons decode: the codec answers outside the test's fake clock.
Future<void> _decodeIcons(WidgetTester tester) async {
  for (var i = 0; i < 5; i++) {
    await tester.runAsync(() => Future<void>.delayed(const Duration(milliseconds: 50)));
    await tester.pump();
  }
}
