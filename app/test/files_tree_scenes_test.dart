// The Files panel as a tree and the viewer of JSON drawn for the pictures of the samples, in both brightnesses: three levels open at 320 and
// 420, a phone, the filter in use, a folder that failed, and a document filtered. Without CANOA_SAMPLES_DIR nothing here runs.
@TestOn('vm')
@Timeout(Duration(minutes: 3))
library;

import 'dart:convert';
import 'dart:typed_data';

import 'package:caney/appearance.dart' show AppWordsScope, CaneyWords;
import 'package:caney/shell.dart' show ShellWordsScope;
import 'package:canoa/desktop/control_client.dart' show ControlFailed;
import 'package:canoa/files/viewers/file_sample.dart';
import 'package:canoa/files/viewers/structured_viewer.dart';
import 'package:canoa/l10n/app_text.dart';
import 'package:canoa/served/host_files.dart';
import 'package:canoa/surfaces/files_surface.dart';
import 'package:canoa/theme/look.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';

import 'fixtures/sample_render.dart';

const _folders = {
  '/work/canoa': ['crates/', 'docs/', 'app/', 'Cargo.toml', 'README.md'],
  '/work/canoa/app': ['lib/', 'test/', 'pubspec.yaml'],
  '/work/canoa/app/lib': ['surfaces/', 'files/', 'main.dart'],
  '/work/canoa/app/lib/surfaces': ['files_surface.dart', 'files_tree.dart', 'terminal_surface.dart'],
  '/work/canoa/docs': ['host.md', 'configuration.md'],
};

const _json = '{"name": "canoa", "version": "0.4.1", "stack": {"core": {"language": "rust", "workspace": ["crates", "extensions"]}, '
    '"ui": {"framework": "flutter", "language": "dart"}}, "ports": [7800, 7801], "private": true}';

final class _Host implements WorkspaceFiles {
  @override
  Future<HostFolderListing> listFolders({String? path, bool hidden = false, bool files = false}) async {
    final here = path!;
    if (here == '/work/canoa/crates') throw const ControlFailed(-32002, 'that folder is one the person protects');
    final names = _folders[here];
    if (names == null) throw const ControlFailed(-32003, 'no such folder');
    return HostFolderListing(
      path: here,
      parent: null,
      more: false,
      entries: [
        for (final name in names)
          HostFolderEntry(name: name.replaceAll('/', ''), path: '$here/${name.replaceAll('/', '')}', isFolder: name.endsWith('/')),
      ],
    );
  }

  @override
  Future<HostFileRead> readFile(String path, {int? maxBytes}) async {
    final bytes = Uint8List.fromList(utf8.encode(_json));
    return HostFileRead(path: path, name: path.split('/').last, size: bytes.length, kind: 'text', truncated: false, bytes: bytes);
  }
}

Future<void> _draw(WidgetTester tester, Widget panel, Size size, Brightness brightness) async {
  await tester.binding.setSurfaceSize(size);
  addTearDown(() => tester.binding.setSurfaceSize(null));
  final text = AppText(language: 'en');
  await tester.pumpWidget(
    MaterialApp(
      theme: themeFor(LookId.canoa, brightness),
      builder: (context, child) => AppWordsScope(words: text, child: ShellWordsScope(words: text.shell, child: child!)),
      home: Scaffold(body: panel),
    ),
  );
  await tester.pumpAndSettle();
}

Future<void> _open(WidgetTester tester, List<String> names) async {
  for (final name in names) {
    await tester.tap(find.text(name).first);
    await tester.pumpAndSettle();
  }
}

void main() {
  for (final brightness in Brightness.values) {
    final b = brightness.name;
    for (final width in [320.0, 420.0]) {
      testWidgets('samples: three levels open at ${width.toInt()}, $b', skip: samplesSkip, (tester) async {
        await _draw(tester, FilesPanel(files: _Host(), root: '/work/canoa'), Size(width, 640), brightness);
        await _open(tester, ['app', 'lib', 'surfaces']);
        await expectLater(find.byType(FilesPanel), matchesGoldenFile('goldens/files_tree_levels_${width.toInt()}_$b.png'));
      });
    }
    testWidgets('samples: a phone, $b', skip: samplesSkip, (tester) async {
      await _draw(tester, FilesPanel(files: _Host(), root: '/work/canoa'), const Size(390, 780), brightness);
      await _open(tester, ['app', 'lib']);
      await expectLater(find.byType(FilesPanel), matchesGoldenFile('goldens/files_tree_phone_$b.png'));
      await _open(tester, ['main.dart']);
      await expectLater(find.byType(FilesPanel), matchesGoldenFile('goldens/files_tree_phone_file_$b.png'));
    });
    testWidgets('samples: the filter in use, $b', skip: samplesSkip, (tester) async {
      await _draw(tester, FilesPanel(files: _Host(), root: '/work/canoa'), const Size(420, 640), brightness);
      await _open(tester, ['app', 'lib', 'surfaces']);
      await tester.enterText(find.byKey(const ValueKey('files filter')), 'files');
      await tester.pumpAndSettle();
      await expectLater(find.byType(FilesPanel), matchesGoldenFile('goldens/files_tree_filter_$b.png'));
    });
    testWidgets('samples: a folder that failed, $b', skip: samplesSkip, (tester) async {
      await _draw(tester, FilesPanel(files: _Host(), root: '/work/canoa'), const Size(420, 640), brightness);
      await _open(tester, ['docs', 'crates']);
      await expectLater(find.byType(FilesPanel), matchesGoldenFile('goldens/files_tree_failed_$b.png'));
    });
    testWidgets('samples: the JSON viewer with a filter, $b', skip: samplesSkip, (tester) async {
      final bytes = Uint8List.fromList(utf8.encode(_json));
      final sample = FileSample.of(HostFileRead(path: '/w/package.json', name: 'package.json', size: bytes.length, kind: 'text', truncated: false, bytes: bytes));
      await _draw(tester, StructuredTree(sample: sample, format: StructuredFormat.json), const Size(420, 560), brightness);
      await tester.enterText(find.byKey(const ValueKey('tree filter')), 'lang');
      await tester.pump(const Duration(milliseconds: 300));
      await tester.pumpAndSettle();
      await expectLater(find.byType(StructuredTree), matchesGoldenFile('goldens/files_tree_json_filter_$b.png'));
    });
  }
}
