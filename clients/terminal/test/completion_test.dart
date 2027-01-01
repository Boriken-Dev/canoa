import 'dart:io';

import 'package:canoa_terminal/chat.dart';
import 'package:canoa_terminal/files.dart';
import 'package:caney_core/chords.dart';
import 'package:caney_tui/caney_tui.dart';
import 'package:coqui_acp/coqui_acp.dart';
import 'package:coqui_acp_chat/coqui_acp_chat.dart';
import 'package:test/test.dart';

import 'screen.dart';

void main() {
  late ChatSession session;
  late Screen screen;
  late Renderer renderer;
  late Conversation chat;

  void draw() {
    chat.size = renderer.size;
    chat.render(renderer.draw);
  }

  void update(String kind, Map<String, dynamic> data) {
    session.apply(AcpSessionUpdate('s', {'sessionUpdate': kind, ...data}));
    draw();
  }

  Future<void> key(Stroke stroke) => chat.press(stroke);

  setUp(() {
    session = ChatSession(id: 's');
    screen = Screen((columns: 80, rows: 40));
    renderer = Renderer(screen.write, screen.size);
    chat = Conversation(session);
    update('state_update', {'state': 'running'});
  });

  test('the completion lists', () async {
    update('available_commands_update', {
      'availableCommands': [
        {'name': 'review', 'description': 'Look'},
        {'name': 'other', 'description': 'Else'},
      ],
    });
    await key(const Stroke.typed('/'));
    final listed = screen.lines.join('\n');
    expect(listed, contains('  1  /review  Look'));
    expect(listed, contains('  2  /other  Else'));
    await key(const Stroke.typed('2'));
    expect(chat.input.text, '/2');
    chat.input.clear();
    draw();
    await key(const Stroke.typed('/'));
    await key(const Stroke.chord(Chord('Up')));
    await key(const Stroke.chord(Chord('Tab')));
    expect(chat.input.text, '/resume ');

    update('state_update', {'state': 'idle'});
    chat.input.clear();
    draw();
    await key(const Stroke.typed('/re'));
    await expectLater(
      key(const Stroke.chord(Chord('Enter'))),
      throwsA(isA<StateError>()),
    );
    expect(chat.input.text, isEmpty);

    chat.completeFiles = (prefix) async => [
      for (var i = 0; i < 22; i++) 'src/f$i.dart',
    ].where((path) => path.startsWith(prefix)).toList();
    await key(const Stroke.typed('@s'));
    final files = screen.lines.join('\n');
    expect(files, contains('  1  src/f0.dart'));
    expect(files, contains('  20  src/f19.dart'));
    expect(files, contains(tr('more_files', {'count': 2})));
    await key(const Stroke.chord(Chord('Up')));
    await key(const Stroke.chord(Chord('Tab')));
    expect(chat.input.text, '@src/f19.dart ');

    chat.input.clear();
    chat.completeFiles = (prefix) async => ['src/'];
    await key(const Stroke.typed('@s'));
    await key(const Stroke.chord(Chord('Tab')));
    expect(chat.input.text, '@src/', reason: 'a folder is gone on into');
    chat.input.clear();

    update('config_option_update', {
      'configOptions': [
        {
          'id': 'model',
          'name': 'Model',
          'category': 'model',
          'currentValue': 'default',
          'options': [
            {'value': 'default', 'name': 'Default model'},
          ],
        },
        {
          'id': 'mode',
          'name': 'Mode',
          'category': 'mode',
          'currentValue': 'accept_edits',
          'options': [
            {'value': 'accept_edits', 'name': 'accept_edits'},
          ],
        },
      ],
    });
    update('usage_update', {'used': 60, 'size': 100});
    final status = screen.lines.join('\n');
    expect(status, contains('Default model'));
    expect(status, contains('Accept edits'));
    expect(status, contains(tr('context', {'n': 40})));

    expect(
      matchingPaths(['note.txt', 'src/a.dart', '.secret', 'src/.hide'], ''),
      ['note.txt'],
    );
    expect(matchingPaths(['src/a.dart', 'src/b.dart', 'lib/a.dart'], 'src/'), [
      'src/a.dart',
      'src/b.dart',
    ]);
    expect(matchingPaths(['a.dart'], '../x'), isEmpty);

    final root = await Directory.systemTemp.createTemp('canoa-tui-files-');
    try {
      await Directory('${root.path}${Platform.pathSeparator}src').create();
      await File(
        '${root.path}${Platform.pathSeparator}note.txt',
      ).writeAsString('a');
      await File(
        '${root.path}${Platform.pathSeparator}.hidden',
      ).writeAsString('no');
      await File(
        '${root.path}${Platform.pathSeparator}src${Platform.pathSeparator}main.dart',
      ).writeAsString('b');
      expect(
        await filesInFolder(root.path, ''),
        containsAll(['note.txt', 'src/']),
      );
      expect(await filesInFolder(root.path, ''), isNot(contains('.hidden')));
      expect(
        await filesInFolder(root.path, ''),
        isNot(contains('src/main.dart')),
      );
      expect(await filesInFolder(root.path, 'src/m'), ['src/main.dart']);
      expect(await filesInFolder(root.path, '../x'), isEmpty);
    } finally {
      await root.delete(recursive: true);
    }

    chat.input.clear();
    chat.plain = true;
    final plainText = StringBuffer();
    final plain = Renderer.plain(
      plainText.write,
      size: (columns: 80, rows: 12),
      settle: const Duration(days: 1),
    );
    void show() {
      chat.size = plain.size;
      chat.render(plain.draw);
    }

    show();
    await key(const Stroke.typed('/'));
    final once = plainText.toString();
    expect(once, contains('  1  /review  Look'));
    expect(once, contains('  2  /other  Else'));
    expect(once, isNot(contains('\x1b')));
    final written = plainText.length;
    await key(const Stroke.chord(Chord('Down')));
    expect(plainText.length, written);
  });

  test('what is left is of the tightest allowance of the model in use', () {
    const report = UsageReport(
      supported: true,
      buckets: [
        UsageBucket(id: 'week', used: 250, limit: 1000),
        UsageBucket(id: 'hours', remaining: 40, limit: 100),
        UsageBucket(
          id: 'big',
          used: 900,
          limit: 1000,
          models: UsageCoverage('only', ['big']),
        ),
        UsageBucket(id: 'off', used: 1, limit: 1, status: 'disabled'),
        UsageBucket(id: 'unmeasured', remaining: 3),
      ],
    );
    expect(allowanceLeft(report, 'small'), 40);
    expect(allowanceLeft(report, 'big'), 10);
    expect(allowanceLeft(const UsageReport(supported: true), null), isNull);
  });
}
