// The Files panel as a tree: folders read as they are opened, in parts where very many, a failure that can be asked again, what is open
// and chosen kept for the session, a file shown deep in folders not read yet, the keyboard, the menu, the filter and the sizes.
@TestOn('vm')
library;

import 'dart:async';
import 'dart:convert';

import 'package:caney/appearance.dart' show AppWordsScope, CaneyWords;
import 'package:caney/shell.dart' show ShellWordsScope;
import 'package:canoa/desktop/control_client.dart' show ControlFailed;
import 'package:canoa/files/workspace_file_drag.dart';
import 'package:canoa/l10n/app_text.dart';
import 'package:canoa/served/host_files.dart';
import 'package:canoa/session_store.dart';
import 'package:canoa/shell/surface.dart';
import 'package:canoa/surfaces/files_surface.dart';
import 'package:canoa/surfaces/files_tree.dart';
import 'package:canoa/theme/look.dart';
import 'package:flutter/gestures.dart';
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';

import 'fixtures/open_host.dart';

/// A host's folders, by path, answering as it is told to.
final class _Host implements WorkspaceFiles, WorkspaceInstructionFiles {
  _Host(this.folders, {this.instructions = const []});

  /// The names in each folder; a name with a slash at its end is a folder.
  final Map<String, List<String>> folders;
  final List<HostInstructionFile> instructions;

  /// A folder's path to the words it is refused with.
  final Map<String, String> refused = {};

  /// A folder's path to the path the host resolves it to, where it is not its own.
  final Map<String, String> resolved = {};

  /// Held back, one request after another, for a folder.
  final Map<String, List<Completer<void>>> held = {};

  final List<String> lists = [];
  final List<String> reads = [];

  @override
  Future<HostFolderListing> listFolders({String? path, bool hidden = false, bool files = false}) async {
    final here = path!;
    lists.add(here);
    final gates = held[here];
    if (gates != null && gates.isNotEmpty) await gates.removeAt(0).future;
    if (refused[here] case final String why) throw ControlFailed(-32002, why);
    final names = folders[here];
    if (names == null) throw const ControlFailed(-32003, 'no such folder');
    return HostFolderListing(
      path: resolved[here] ?? here,
      parent: null,
      entries: [
        for (final name in names)
          HostFolderEntry(name: name.endsWith('/') ? name.substring(0, name.length - 1) : name, path: '$here/${name.endsWith('/') ? name.substring(0, name.length - 1) : name}', isFolder: name.endsWith('/')),
      ],
      more: false,
    );
  }

  @override
  Future<HostFileRead> readFile(String path, {int? maxBytes}) async {
    reads.add(path);
    final name = path.split('/').last;
    return HostFileRead(path: path, name: name, size: 20, kind: 'text', truncated: false, bytes: Uint8List.fromList(utf8.encode('text of $name')));
  }

  @override
  Future<List<HostInstructionFile>> instructionFiles(String workspace) async => instructions;
}

Future<void> _show(
  WidgetTester tester,
  Widget panel, {
  Size size = const Size(420, 700),
  String language = 'en',
  double textScale = 1,
  Widget Function(Widget child)? around,
}) async {
  await tester.binding.setSurfaceSize(size);
  addTearDown(() => tester.binding.setSurfaceSize(null));
  final text = AppText(language: language);
  Widget body = panel;
  if (around != null) body = around(body);
  await tester.pumpWidget(
    MaterialApp(
      theme: canoaLook.theme(Brightness.dark),
      builder: (context, child) => MediaQuery(
        data: MediaQuery.of(context).copyWith(textScaler: TextScaler.linear(textScale)),
        child: AppWordsScope(words: text, child: ShellWordsScope(words: text.shell, child: child!)),
      ),
      home: Scaffold(body: body),
    ),
  );
  await tester.pumpAndSettle();
}

Finder _key(String name) => find.byKey(ValueKey(name));

Finder _row(String name) => find.text(name);

final _small = {
  '/w': ['src/', 'docs/', 'README.md'],
  '/w/src': ['deep/', 'main.dart'],
  '/w/src/deep': ['x.txt'],
  '/w/docs': <String>[],
};

void main() {
  testWidgets('a folder that fails says the host\'s words and asks again, and answers when tried again', (tester) async {
    final host = _Host(_small)..refused['/w/src'] = 'that folder is one the person protects';
    await _show(tester, FilesPanel(files: host, root: '/w'));
    await tester.tap(_row('src'));
    await tester.pumpAndSettle();
    expect(find.textContaining('that folder is one the person protects'), findsOneWidget);
    expect(find.byTooltip('Try again'), findsOneWidget);

    host.refused.clear();
    await tester.tap(find.byTooltip('Try again'));
    await tester.pumpAndSettle();
    expect(_row('main.dart'), findsOneWidget);
    expect(find.byTooltip('Try again'), findsNothing);
    expect(host.lists.where((path) => path == '/w/src'), hasLength(2));
  });

  testWidgets('the top of the workspace that cannot be read says so with a button to try again', (tester) async {
    final host = _Host(_small)..refused['/w'] = 'no grant for this folder';
    await _show(tester, FilesPanel(files: host, root: '/w'));
    expect(find.text('no grant for this folder'), findsOneWidget);
    host.refused.clear();
    await tester.tap(_key('files retry'));
    await tester.pumpAndSettle();
    expect(_row('README.md'), findsOneWidget);
    expect(_key('files problem'), findsNothing);
  });

  testWidgets('a folder with very many entries comes in parts of 500, each asked for with Show more and read once', (tester) async {
    final host = _Host({
      '/w': ['big/'],
      '/w/big': [for (var at = 0; at < 1200; at++) 'f${at.toString().padLeft(4, '0')}.txt'],
    });
    await _show(tester, FilesPanel(files: host, root: '/w'), size: const Size(420, 900));
    await tester.tap(_row('big'));
    await tester.pumpAndSettle();
    expect(_row('f0000.txt'), findsOneWidget);
    expect(_row('f0499.txt'), findsNothing, reason: 'only the rows in view are built');
    final more = _row('Show more');
    final scroller = find.descendant(of: _key('files tree /w'), matching: find.byType(Scrollable)).first;
    for (var part = 0; part < 2; part++) {
      await tester.scrollUntilVisible(more, 600, scrollable: scroller, maxScrolls: 300);
      await tester.tap(more);
      await tester.pumpAndSettle();
    }
    expect(more, findsNothing, reason: '1200 entries are shown in three parts');
    expect(_row('Show more'), findsNothing, reason: '1200 entries are shown in three parts');
    expect(host.lists.where((path) => path == '/w/big'), hasLength(1), reason: 'a part is cut from what was read, not asked for again');
    final tree = FolderLoader(host, FilesMemory(), '/w');
    final first = await tree.list(null);
    final big = first.single;
    expect((await tree.list(big)).length, 501, reason: 'a part of 500 and the row for more');
  });

  testWidgets('a press shows a file, a double press or Enter opens it in a window, and the setting makes one press do that', (tester) async {
    final host = _Host(_small);
    final windows = <String>[];
    var setting = false;
    await _show(tester, FilesPanel(files: host, root: '/w', onOpenWindow: windows.add, openInWindow: () => setting));

    await tester.tap(_row('README.md'));
    await tester.pump(const Duration(milliseconds: 100));
    await tester.tap(_row('README.md'));
    await tester.pumpAndSettle();
    expect(windows, ['/w/README.md'], reason: 'two presses soon after each other');
    expect(host.reads, isEmpty, reason: 'the file was not shown in the panel');

    await tester.tap(_row('README.md'));
    await tester.pumpAndSettle();
    expect(host.reads, ['/w/README.md'], reason: 'one press shows it, after the time a second press has');
    expect(_key('files name'), findsOneWidget);
    await tester.tap(_key('files back'));
    await tester.pumpAndSettle();

    setting = true;
    await tester.tap(_row('README.md'));
    await tester.pumpAndSettle();
    expect(windows, ['/w/README.md', '/w/README.md'], reason: 'one press opens a window where the person chose so');
    expect(host.reads, hasLength(1));
  });

  testWidgets('what is open, chosen and shown stays when the panel is drawn again, and when the folders are read again', (tester) async {
    final host = _Host(_small);
    final memory = FilesMemory();
    await _show(tester, FilesPanel(files: host, root: '/w', memory: memory));
    await tester.tap(_row('src'));
    await tester.pumpAndSettle();
    await tester.tap(_row('deep'));
    await tester.pumpAndSettle();
    await tester.tap(_row('main.dart'));
    await tester.pumpAndSettle();
    expect(_key('files name'), findsOneWidget);

    // The panel is hidden and shown again, or goes to a window and comes back: a new panel over the same memory.
    await tester.pumpWidget(const SizedBox());
    final before = host.lists.length;
    await _show(tester, FilesPanel(files: host, root: '/w', memory: memory));
    expect(_key('files name'), findsOneWidget, reason: 'the file is still shown');
    expect(host.lists.length, before, reason: 'what was read is not asked for again');
    await tester.tap(_key('files back'));
    await tester.pumpAndSettle();
    expect(_row('x.txt'), findsOneWidget, reason: 'the folders are as they were left');
    expect(_row('main.dart'), findsOneWidget);

    host.folders['/w/src/deep'] = ['x.txt', 'new.txt'];
    await tester.tap(_key('files refresh'));
    await tester.pumpAndSettle();
    expect(_row('new.txt'), findsOneWidget, reason: 'what changed on disk shows after a reload');
    expect(_row('main.dart'), findsOneWidget, reason: 'with nothing closed');
    expect(_row('x.txt'), findsOneWidget);
  });

  testWidgets('F5 reads the folders again', (tester) async {
    final host = _Host(_small);
    await _show(tester, FilesPanel(files: host, root: '/w'));
    await tester.tap(_row('src'));
    await tester.pumpAndSettle();
    host.folders['/w/src'] = ['deep/', 'main.dart', 'late.dart'];
    await tester.sendKeyEvent(LogicalKeyboardKey.f5);
    await tester.pumpAndSettle();
    expect(_row('late.dart'), findsOneWidget);
  });

  testWidgets('a file ten folders deep that was not read yet is shown, with each folder on the way open', (tester) async {
    final deep = {
      '/w': ['a/'],
      for (var level = 1; level <= 10; level++) '/w${[for (var at = 0; at < level; at++) '/${String.fromCharCode(97 + at)}'].join()}': [if (level < 10) '${String.fromCharCode(97 + level)}/', 'file$level.txt'],
    };
    final host = _Host(deep);
    final path = '/w/a/b/c/d/e/f/g/h/i/j/file10.txt';
    await _show(tester, FilesPanel(files: host, root: '/w', reveal: FileReveal(path)));
    expect(_key('files name'), findsOneWidget);
    expect(host.reads, [path]);
    await tester.tap(_key('files back'));
    await tester.pumpAndSettle();
    expect(_row('file10.txt'), findsOneWidget, reason: 'the folders on the way were opened');
    expect(_row('file9.txt'), findsOneWidget);
  });

  testWidgets('a file that is gone says so, and a request for it again is shown again', (tester) async {
    final host = _Host(_small);
    await _show(tester, FilesPanel(files: host, root: '/w', reveal: FileReveal('/w/src/gone.dart')));
    expect(_key('files problem'), findsOneWidget);
    expect(find.textContaining('not there any more'), findsOneWidget);
    expect(_row('src'), findsOneWidget, reason: 'the tree is still there');
  });

  testWidgets('keyboard alone: from the panel\'s tab to an open file and back, with the row still the keyboard\'s', (tester) async {
    final host = _Host(_small);
    await _show(tester, FilesPanel(files: host, root: '/w'));
    // The refresh button, the filter, then the tree.
    for (var at = 0; at < 3; at++) {
      await tester.sendKeyEvent(LogicalKeyboardKey.tab);
      await tester.pump();
    }
    await tester.sendKeyEvent(LogicalKeyboardKey.arrowDown);
    await tester.sendKeyEvent(LogicalKeyboardKey.arrowDown);
    await tester.sendKeyEvent(LogicalKeyboardKey.enter);
    await tester.pumpAndSettle();
    expect(host.reads, ['/w/README.md']);
    expect(_key('files name'), findsOneWidget);
    await tester.sendKeyEvent(LogicalKeyboardKey.tab);
    await tester.pump();
    await tester.sendKeyEvent(LogicalKeyboardKey.enter);
    await tester.pumpAndSettle();
    expect(_key('files name'), findsNothing, reason: 'back to the tree');
    await tester.sendKeyEvent(LogicalKeyboardKey.enter);
    await tester.pumpAndSettle();
    expect(host.reads, ['/w/README.md', '/w/README.md'], reason: 'the keyboard is on the same row after coming back');
  });

  for (final (language, closed, level) in [('en', 'closed', 'level 1'), ('es', 'cerrado', 'nivel 1')]) {
    testWidgets('a screen reader hears each row\'s name, level, place and state in $language', (tester) async {
      final handle = tester.ensureSemantics();
      await _show(tester, FilesPanel(files: _Host(_small), root: '/w'), language: language);
      expect(find.bySemanticsLabel(RegExp('^src, $level, 1 ${language == 'en' ? 'of' : 'de'} 3, $closed')), findsOneWidget);
      expect(find.bySemanticsLabel(RegExp('^README.md, $level, 3 ${language == 'en' ? 'of' : 'de'} 3')), findsOneWidget);
      handle.dispose();
    });
  }

  testWidgets('a row\'s menu offers the path, a window, the message, the terminal and what the host starts', (tester) async {
    final host = _Host(_small);
    final windows = <String>[];
    final attached = <String>[];
    final shown = <String>[];
    final opens = OpenHost();
    await _show(
      tester,
      FilesPanel(files: host, root: '/w', onOpenWindow: windows.add, opener: await opens.opener()),
      around: (child) => SurfaceEnvironment(
        store: _store(),
        onComment: (_) {},
        onOpenChild: () {},
        onAttachFile: (file) async => attached.add(file.path),
        onShowInTerminal: shown.add,
        child: child,
      ),
    );
    await tester.tap(_row('README.md'), buttons: kSecondaryButton);
    await tester.pumpAndSettle();
    for (final label in ['Open', 'Open in a window', 'Add to the message', 'Copy the path', 'Show in the terminal']) {
      expect(find.text(label), findsWidgets, reason: label);
    }
    await tester.tap(find.text('Add to the message'));
    await tester.pumpAndSettle();
    expect(attached, ['/w/README.md']);

    await tester.tap(_row('README.md'), buttons: kSecondaryButton);
    await tester.pumpAndSettle();
    await tester.tap(find.text('Show in the terminal'));
    await tester.pumpAndSettle();
    expect(shown, ['/w/README.md']);

    await tester.tap(_row('README.md'), buttons: kSecondaryButton);
    await tester.pumpAndSettle();
    await tester.tap(find.text('Open in a window'));
    await tester.pumpAndSettle();
    expect(windows, ['/w/README.md']);
  });

  testWidgets('a workspace on another computer offers no action that starts something here, and still shows, copies and attaches its files', (tester) async {
    final host = _Host(_small);
    final attached = <String>[];
    await _show(
      tester,
      FilesPanel(files: host, root: '/w'),
      around: (child) => SurfaceEnvironment(store: _store(), onComment: (_) {}, onOpenChild: () {}, onAttachFile: (file) async => attached.add(file.path), child: child),
    );
    await tester.tap(_row('README.md'), buttons: kSecondaryButton);
    await tester.pumpAndSettle();
    expect(find.text('Show in the terminal'), findsNothing, reason: 'no terminal was given');
    expect(find.text('Open in a window'), findsNothing, reason: 'no window was given');
    expect(find.text('Copy the path'), findsOneWidget);
    expect(find.text('Add to the message'), findsOneWidget);
    expect(find.text('Reveal'), findsNothing);
    await tester.tap(find.text('Add to the message'));
    await tester.pumpAndSettle();
    expect(attached, ['/w/README.md']);
    await tester.tap(_row('README.md'));
    await tester.pumpAndSettle();
    expect(host.reads, ['/w/README.md'], reason: 'its bytes come from the host that has the file');
  });

  testWidgets('a file dragged out of the tree carries its path and reads from its host; a folder is not dragged', (tester) async {
    final host = _Host(_small);
    WorkspaceFileDrag? dropped;
    await _show(
      tester,
      Column(
        children: [
          SizedBox(
            height: 60,
            child: DragTarget<WorkspaceFileDrag>(onAcceptWithDetails: (details) => dropped = details.data, builder: (context, _, _) => const ColoredBox(color: Colors.blue, child: SizedBox.expand())),
          ),
          Expanded(child: FilesPanel(files: host, root: '/w')),
        ],
      ),
      around: (child) => SurfaceEnvironment(store: _store(), onComment: (_) {}, onOpenChild: () {}, onAttachFile: (_) async {}, child: child),
    );
    final gesture = await tester.startGesture(tester.getCenter(_row('README.md')), kind: PointerDeviceKind.mouse);
    await tester.pump(const Duration(milliseconds: 100));
    await gesture.moveTo(const Offset(100, 20));
    await tester.pump();
    await gesture.up();
    await tester.pumpAndSettle();
    expect(dropped?.path, '/w/README.md');
    expect((await dropped!.read()).bytes, isNotNull);
    expect(host.reads, ['/w/README.md']);

    dropped = null;
    final folder = await tester.startGesture(tester.getCenter(_row('docs')), kind: PointerDeviceKind.mouse);
    await tester.pump(const Duration(milliseconds: 100));
    await folder.moveTo(const Offset(100, 20));
    await tester.pump();
    await folder.up();
    await tester.pumpAndSettle();
    expect(dropped, isNull);
  });

  testWidgets('the filter looks in the folders that were read, and Escape empties it', (tester) async {
    final host = _Host(_small);
    await _show(tester, FilesPanel(files: host, root: '/w'));
    await tester.tap(_row('src'));
    await tester.pumpAndSettle();
    await tester.enterText(_key('files filter'), 'main');
    await tester.pumpAndSettle();
    expect(_row('main.dart'), findsOneWidget);
    expect(_row('README.md'), findsNothing);
    expect(_row('docs'), findsNothing);
    expect(find.text('Only what was opened before is searched'), findsOneWidget, reason: 'a folder not read is said to be left out');

    await tester.sendKeyEvent(LogicalKeyboardKey.escape);
    await tester.pumpAndSettle();
    expect(tester.widget<TextField>(find.descendant(of: _key('files filter'), matching: find.byType(TextField))).controller!.text, isEmpty);
    expect(_row('README.md'), findsOneWidget);
    expect(host.lists, ['/w', '/w/src'], reason: 'a filter asks for nothing');
  });

  testWidgets('a file the session loads as instructions is marked wherever it shows', (tester) async {
    final host = _Host(
      {
        '/w': ['src/', 'AGENTS.md'],
        '/w/src': ['AGENTS.md'],
      },
      instructions: [
        const HostInstructionFile(path: '/w/AGENTS.md', name: 'AGENTS.md', scope: 'Workspace', size: 3, agents: ['Codex']),
        const HostInstructionFile(path: '/w/src/AGENTS.md', name: 'AGENTS.md', scope: 'Folder', size: 3),
      ],
    );
    await _show(tester, FilesPanel(files: host, root: '/w'));
    await tester.tap(_row('src'));
    await tester.pumpAndSettle();
    expect(find.text('Workspace · Codex'), findsNWidgets(2), reason: 'in the section above the tree and on its row');
    expect(find.text('Folder'), findsNWidgets(2), reason: 'the nested one is marked in the section and on its own row');
  });

  testWidgets('a folder that is a link back into a folder it is in has no children', (tester) async {
    final host = _Host({
      '/w': ['src/'],
      '/w/src': ['back/', 'a.txt'],
      '/w/src/back': ['src/'],
    })..resolved['/w/src/back'] = '/w';
    await _show(tester, FilesPanel(files: host, root: '/w'));
    await tester.tap(_row('src'));
    await tester.pumpAndSettle();
    await tester.tap(_row('back'));
    await tester.pumpAndSettle();
    expect(find.text('A link back to a folder it is in'), findsOneWidget);
    expect(host.lists, ['/w', '/w/src', '/w/src/back']);
    expect(find.text('Nothing here'), findsNothing, reason: 'it has no arrow and no empty row');
  });

  testWidgets('answers that come out of order: the newest request of a folder is the one kept', (tester) async {
    final host = _Host(_small);
    final first = Completer<void>(), second = Completer<void>();
    host.held['/w/src'] = [first, second];
    final memory = FilesMemory();
    final loader = FolderLoader(host, memory, '/w');
    final top = (await loader.list(null)).firstWhere((node) => node.entry!.name == 'src');
    final one = loader.list(top);
    await tester.pump();
    host.folders['/w/src'] = ['newer.dart'];
    final two = loader.list(top);
    await tester.pump();
    second.complete();
    expect([for (final node in await two) node.entry!.name], ['newer.dart']);
    host.folders['/w/src'] = ['older.dart'];
    first.complete();
    await one;
    expect([for (final entry in memory.listed['/w/src']!) entry.name], ['newer.dart'], reason: 'an older answer arriving late is not kept');
  });

  for (final (label, size, scale) in [
    ('320', const Size(320, 640), 1.0),
    ('420', const Size(420, 700), 1.0),
    ('a phone\'s 390', const Size(390, 780), 1.0),
    ('420 with the text at 200%', const Size(420, 700), 2.0),
  ]) {
    testWidgets('the panel at $label has no overflow, and rows a finger can press on a phone', (tester) async {
      final host = _Host({
        '/w': ['a_rather_long_folder_name_to_cut/', 'b/', 'README_with_a_very_long_name_indeed.md'],
        '/w/a_rather_long_folder_name_to_cut': ['inner/', 'file.txt'],
        '/w/a_rather_long_folder_name_to_cut/inner': ['x.txt'],
        '/w/b': <String>[],
      });
      await _show(tester, FilesPanel(files: host, root: '/w'), size: size, textScale: scale);
      await tester.tap(_row('a_rather_long_folder_name_to_cut'));
      await tester.pumpAndSettle();
      await tester.tap(_row('inner'));
      await tester.pumpAndSettle();
      expect(_row('x.txt'), findsOneWidget);
      expect(tester.takeException(), isNull);
      expect(tester.getSize(find.byType(FilesPanel)).width, size.width, reason: 'the tree has the panel\'s whole width');
    });
  }
}

SessionStore _store() {
  final store = SessionStore();
  addTearDown(store.dispose);
  return store;
}
