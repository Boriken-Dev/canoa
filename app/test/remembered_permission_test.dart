// "Always allow here": the card offers it with its scope on the button, a confirmed rule answers a matching request with allow
// once and nothing else, every use is said in the conversation, and Settings, Permissions lists the rules and revokes them.
import 'dart:async';
import 'dart:convert';
import 'dart:io';

import 'package:canoa/acp/client.dart';
import 'package:canoa/chat/remember_dialog.dart';
import 'package:canoa/config/canoa_config.dart';
import 'package:canoa/forms/form_dialog.dart';
import 'package:canoa/l10n/app_text.dart' show AppTextHost;
import 'package:canoa/desktop/host_control.dart';
import 'package:canoa/desktop/host_tool.dart';
import 'package:canoa/ledger/session_ledger.dart';
import 'package:canoa/main.dart';
import 'package:canoa/permissions/host_paths.dart';
import 'package:canoa/permissions/permission_rules.dart';
import 'package:canoa/popout/popout_conversation.dart';
import 'package:canoa/popout/popout_view.dart' show PopoutChat;
import 'package:canoa/theme/look.dart' show LookId, themeFor;
import 'package:canoa/session_store.dart';
import 'package:flutter/services.dart' show LogicalKeyboardKey;
import 'package:material_ui/material_ui.dart';
import 'package:flutter_test/flutter_test.dart';
import 'fixtures/sample_render.dart' show samplesSkip;
import 'fixtures/settings_fixture.dart';

/// An agent in memory, speaking v1, whose requests are whatever a test says they are.
final class _Agent {
  final incoming = StreamController<String>();
  final sent = <Map<String, dynamic>>[];
  late VerifiedAgent client;

  Future<ChatSession> start(SessionStore store, {String label = 'Scripted', String folder = '/work/calc'}) async {
    client = VerifiedAgent.fromChild(
      label: label,
      messages: incoming.stream,
      decider: store.askPermission,
      close: () async {},
      send: (line) async {
        final message = jsonDecode(line) as Map<String, dynamic>;
        sent.add(message);
        if (message['method'] == 'initialize') {
          reply(message['id'], {'protocolVersion': 1, 'agentCapabilities': <String, Object?>{}});
        } else if (message['method'] == 'session/new') {
          reply(message['id'], {'sessionId': 's1'});
        } else if (message['id'] != null && message['method'] != null && message['method'] != 'session/prompt') {
          reply(message['id'], <String, Object?>{});
        }
      },
    );
    await client.initialize();
    final opened = await client.openSession(cwd: folder);
    final session = store.addProviderSession(title: label, agent: label, peerId: client.peerId, remoteSessionId: opened.id)..cwd = folder;
    store.attachVerifiedClient(session.id, client);
    store.select(session.id);
    return session;
  }

  void reply(Object? id, Object? result) => incoming.add(jsonEncode({'jsonrpc': '2.0', 'id': id, 'result': result}));

  void ask(int id, String title, {String kind = 'execute', Object? rawInput, List<Map<String, Object?>> options = _all, String? toolName}) =>
      incoming.add(jsonEncode({
        'jsonrpc': '2.0', 'id': id, 'method': 'session/request_permission',
        'params': {
          'sessionId': 's1',
          'toolCall': {
            'toolCallId': 't$id', 'title': title, 'kind': kind, 'rawInput': rawInput,
            if (toolName != null) '_meta': {'claudeCode': {'toolName': toolName}},
          },
          'options': options,
        },
      }));

  void run(int id, String command, {List<Map<String, Object?>> options = _all, String? toolName}) =>
      ask(id, 'Run a command', rawInput: {'command': command}, options: options, toolName: toolName);

  void editFile(int id, String path, {List<Map<String, Object?>> options = _all}) =>
      ask(id, 'Edit a file', kind: 'edit', rawInput: {'file_path': path, 'old_string': 'a', 'new_string': 'b'}, options: options);

  void setMode(String value) => incoming.add(jsonEncode({
    'jsonrpc': '2.0', 'method': 'session/update',
    'params': {'sessionId': 's1', 'update': {'sessionUpdate': 'config_option_update', 'configOptions': [
      {'id': 'mode', 'name': 'Mode', 'category': 'mode', 'type': 'select', 'currentValue': value, 'options': [
        {'value': 'manual', 'name': 'Manual'}, {'value': 'accept_edits', 'name': 'Accept edits'},
      ]},
    ]}},
  }));

  Map<String, dynamic>? answerTo(int id) => sent.where((message) => message['id'] == id && message['method'] == null).firstOrNull;

  Object? chose(int id) => answerTo(id)?['result']?['outcome']?['optionId'];
}

const _all = [
  {'optionId': 'allow-always', 'name': 'Yes, and do not ask again', 'kind': 'allow_always'},
  {'optionId': 'allow-once', 'name': 'Yes', 'kind': 'allow_once'},
  {'optionId': 'reject', 'name': 'No', 'kind': 'reject_once'},
];
const _alwaysOnly = [
  {'optionId': 'allow-always', 'name': 'Always', 'kind': 'allow_always'},
  {'optionId': 'reject', 'name': 'No', 'kind': 'reject_once'},
];
const _noAllow = [
  {'optionId': 'reject', 'name': 'No', 'kind': 'reject_once'},
];

Future<void> _settle(WidgetTester tester) async {
  for (var round = 0; round < 3; round++) {
    await tester.runAsync(() => Future<void>.delayed(const Duration(milliseconds: 20)));
    await tester.pump();
  }
}

final class _Shown {
  _Shown(this.agent, this.session, this.store, this.rules, this.backend);
  final _Agent agent;
  final ChatSession session;
  final SessionStore store;
  final PermissionRules rules;
  final MemoryLedgerBackend backend;

  /// The host the session's files are on, when a test gave it one.
  _FileHost? host;
}

/// Links that lead nowhere else.
String? _plain(String path) => path;

/// A host's control channel in memory: [answer] gives each method's result, or an error when it returns a string starting `error:`.
final class _FileHost implements HostLink {
  _FileHost(this.answer);

  final Object? Function(String method, Map<String, Object?> params) answer;
  final asked = <(String, Map<String, Object?>)>[];
  final _out = StreamController<String>();

  @override
  Stream<String> get messages => _out.stream;

  @override
  Future<void> send(String message) async {
    final request = jsonDecode(message) as Map<String, Object?>;
    final method = request['method']! as String;
    final params = (request['params'] as Map?)?.cast<String, Object?>() ?? const {};
    asked.add((method, params));
    final result = answer(method, params);
    final reply = result is String && result.startsWith('error:')
        ? {'error': {'code': -32003, 'message': result.substring(6)}}
        : {'result': result};
    _out.add(jsonEncode({'jsonrpc': '2.0', 'id': request['id'], ...reply}));
  }

  @override
  Future<void> close() => _out.close();
}

Future<_Shown> _shown(WidgetTester tester,
    {PermissionRules? rules, MemoryLedgerBackend? backend, String mode = 'manual', bool Function(ChatSession)? pathsOnHost, CanoaConfig config = const CanoaConfig()}) async {
  await tester.binding.setSurfaceSize(const Size(1100, 900));
  addTearDown(() => tester.binding.setSurfaceSize(null));
  final kept = backend ?? MemoryLedgerBackend();
  final list = rules ?? PermissionRules(kept, real: _plain);
  final store = SessionStore(rules: list)..pathsOnHost = pathsOnHost ?? ((session) => session.place == SessionPlace.local);
  final agent = _Agent();
  final session = await tester.runAsync(() => agent.start(store)) as ChatSession;
  await tester.pumpWidget(CanoaApp(store: store, config: config));
  await tester.pump();
  agent.setMode(mode);
  await _settle(tester);
  return _Shown(agent, session, store, list, kept);
}

/// The button that opens the dialog on a page of its own, where the dialog is tested alone.
final _offer = find.byKey(const Key('always-allow-here'));
final _lasting = find.byKey(const Key('choice-lasting-0'));

/// A request for `npm test` in the conversation's own window.
Future<(_Shown, LiveConversation)> _windowOf(WidgetTester tester) async {
  final s = await _shown(tester);
  s.agent.run(1, 'npm test');
  await _settle(tester);
  final view = LiveConversation(s.store, s.session, clientId: 'window-0');
  addTearDown(view.end);
  await tester.pumpWidget(MaterialApp(
    theme: themeFor(LookId.canoa, tester.platformDispatcher.platformBrightness),
    builder: (context, home) => AppTextHost(language: null, child: home!),
    home: PopoutChat(conversation: view),
  ));
  await tester.pump();
  return (s, view);
}

Future<void> _openChoices(WidgetTester tester) async {
  if (_lasting.evaluate().isNotEmpty || find.byKey(const Key('permission-more')).evaluate().isEmpty) return;
  await tester.tap(find.byKey(const Key('permission-more')));
  await tester.pump();
  await tester.pump(const Duration(milliseconds: 300));
}

/// Presses "Always allow here", the row under More choices.
Future<void> _tapOffer(WidgetTester tester) async {
  await _openChoices(tester);
  await tester.ensureVisible(_lasting);
  await tester.tap(_lasting);
}

/// Whether the card offers "Always allow here" among its choices.
Future<void> _expectOffer(WidgetTester tester, bool offered, {String? reason}) async {
  await _openChoices(tester);
  expect(_lasting, offered ? findsOneWidget : findsNothing, reason: reason);
}

/// A rule as the dialog would make it for [s]'s session.
PermissionRule _add(_Shown s, {String kind = 'execute', required RuleType type, required String value, String toolName = ''}) =>
    s.rules.add(source: 'Scripted', peer: s.session.peerId ?? '', folder: '/work/calc', kind: kind, toolName: toolName, type: type, value: value)!;

/// Taps confirm and expects the dialog to stay, with its problem shown.
Future<void> _confirmKeeping(WidgetTester tester) async {
  await tester.tap(find.byKey(const Key('rule-confirm')));
  await tester.pump();
}

Future<void> _confirm(WidgetTester tester) async {
  await tester.tap(find.byKey(const Key('rule-confirm')));
  await _settle(tester);
}

/// A rules file whose reads wait while [hold] is set, as a slow disk does.
final class _GatedBackend implements LedgerBackend {
  String? document;
  bool hold = false;
  final _waiting = <Completer<void>>[];

  void release() {
    hold = false;
    for (final waiting in _waiting) {
      waiting.complete();
    }
    _waiting.clear();
  }

  @override
  String get location => 'a slow file';

  @override
  Future<String?> read() async {
    if (hold) {
      final waiting = Completer<void>();
      _waiting.add(waiting);
      await waiting.future;
    }
    return document;
  }

  @override
  Future<void> write(String document) async => this.document = document;
}

/// A file whose writes fail while [fail] is set.
final class _FailingWrite implements LedgerBackend {
  bool fail = true;
  String? document;

  @override
  String get location => 'a full disk';

  @override
  Future<String?> read() async => document;

  @override
  Future<void> write(String document) async {
    if (fail) throw const FileSystemException('disk full');
    this.document = document;
  }
}

/// A file whose lock is never free.
final class _NoLock implements LedgerBackend, LockableBackend {
  @override
  String get location => 'a locked file';

  @override
  Future<String?> read() async => null;

  @override
  Future<void> write(String document) async {}

  @override
  Future<T> exclusively<T>(Future<T> Function() body, {Duration timeout = const Duration(seconds: 2)}) async {
    throw TimeoutException('the lock was not free in ${timeout.inMilliseconds} ms', timeout);
  }
}

void raceTests() {
  group('a request waiting for the rules to be read again', () {
    Future<(_Shown, _GatedBackend)> gated(WidgetTester tester, {String mode = 'manual'}) async {
      final backend = _GatedBackend();
      final s = await _shown(tester, rules: PermissionRules(backend, real: _plain), mode: mode);
      _add(s, type: RuleType.command, value: 'npm test');
      await tester.runAsync(s.rules.settled);
      backend.hold = true;
      return (s, backend);
    }

    Future<void> done(WidgetTester tester, _Shown s, _GatedBackend backend) async {
      await tester.runAsync(() async => backend.release());
      await _settle(tester);
    }

    testWidgets('is dropped when the person presses Stop meanwhile, and not answered allow once after it', (tester) async {
      final (s, backend) = await gated(tester);
      s.agent.run(1, 'npm test');
      await _settle(tester);
      expect(s.session.pendingPermissions, isEmpty, reason: 'it waits on the read');
      await tester.runAsync(s.store.cancelActiveSession);
      await done(tester, s, backend);
      expect(s.agent.chose(1), isNull, reason: 'a turn that was stopped is not allowed to go on');
      expect(s.agent.answerTo(1)?['result'], {'outcome': {'outcome': 'cancelled'}});
      expect(s.rules.rules.single.fired, 0);
      expect(s.session.messages.where((m) => m.text.contains('A remembered rule allowed')), isEmpty);
    });

    testWidgets('is dropped when the conversation is closed meanwhile', (tester) async {
      final (s, backend) = await gated(tester);
      s.agent.run(1, 'npm test');
      await _settle(tester);
      await tester.runAsync(() => s.store.close(s.session));
      await done(tester, s, backend);
      expect(s.agent.chose(1), isNull);
      expect(s.rules.rules.single.fired, 0);
    });

    testWidgets('is not answered by a rule once the mode accepts edits, which it learns of meanwhile', (tester) async {
      final (s, backend) = await gated(tester);
      s.agent.run(1, 'npm test');
      await _settle(tester);
      s.agent.setMode('accept_edits');
      await _settle(tester);
      await done(tester, s, backend);
      expect(s.agent.answerTo(1), isNull);
      expect(s.session.pendingPermissions, hasLength(1), reason: 'it asks, as the mode now says');
      expect(s.rules.rules.single.fired, 0);
    });

    testWidgets('is answered by Bypass, not by the rule, when Bypass was chosen meanwhile', (tester) async {
      final (s, backend) = await gated(tester);
      s.agent.run(1, 'npm test');
      await _settle(tester);
      s.session.chat.presetBypass(true);
      await done(tester, s, backend);
      expect(s.agent.chose(1), 'allow-once');
      expect(s.rules.rules.single.fired, 0, reason: 'Bypass answered it');
      expect(s.session.messages.where((m) => m.text.contains('Bypass allowed')), isNotEmpty);
    });

    testWidgets('is answered cancelled the moment Stop is pressed, without waiting for the read', (tester) async {
      final (s, backend) = await gated(tester);
      s.agent.run(1, 'npm test');
      s.agent.run(2, 'cargo test');
      await _settle(tester);
      expect(s.agent.answerTo(1), isNull, reason: 'the read is still held');
      await tester.runAsync(s.store.cancelActiveSession);
      await _settle(tester);
      expect(s.agent.answerTo(1)?['result'], {'outcome': {'outcome': 'cancelled'}}, reason: 'answered with the read still held');
      expect(s.agent.answerTo(2)?['result'], {'outcome': {'outcome': 'cancelled'}});
      await done(tester, s, backend);
      expect(s.rules.rules.single.fired, 0);
      expect(s.session.pendingPermissions, isEmpty);
    });

    testWidgets('a rules file that failed to read is read again for the next request, so the rules come back', (tester) async {
      final s = await _shown(tester);
      _add(s, type: RuleType.command, value: 'npm test');
      await tester.runAsync(s.rules.settled);
      final good = s.backend.document;
      s.backend.document = '{not json';
      s.agent.run(1, 'npm test');
      await _settle(tester);
      expect(s.agent.answerTo(1), isNull, reason: 'a file that cannot be read applies no rule');
      expect(s.rules.problem, isNotNull);
      s.store.cancelPermission(s.session);
      s.backend.document = good;
      s.agent.run(2, 'npm test');
      await _settle(tester);
      expect(s.agent.chose(2), 'allow-once', reason: 'no restart was needed');
      expect(s.rules.problem, isNull);
    });

    testWidgets('a lock that is not free in time means the request is asked, not matched', (tester) async {
      final s = await _shown(tester, rules: PermissionRules(_NoLock(), real: _plain, lockTimeout: const Duration(milliseconds: 50)));
      _add(s, type: RuleType.command, value: 'npm test');
      s.agent.run(1, 'npm test');
      await _settle(tester);
      expect(s.agent.answerTo(1), isNull);
      expect(s.session.pendingPermissions, hasLength(1));
      expect(s.rules.rules, isEmpty, reason: 'a read that gave up applies nothing');
    });

    testWidgets('keeps the cards in the order the requests came, whether or not they needed the read', (tester) async {
      final (s, backend) = await gated(tester);
      s.agent.run(1, 'cargo test');
      s.agent.ask(2, 'Read a file', kind: 'read', rawInput: {'file_path': '/work/calc/a'});
      s.agent.run(3, 'cargo build');
      await _settle(tester);
      expect(s.session.pendingPermissions, isEmpty, reason: 'the later ones do not pass the first');
      await done(tester, s, backend);
      expect([for (final asked in s.session.pendingPermissions) asked.toolCallId], ['t1', 't2', 't3']);
    });
  });
}

void toolRuleTests() {
  group('a rule for an MCP tool is held to the mode like a command', () {
    testWidgets('it does not apply while the mode accepts edits, and it is not offered', (tester) async {
      final s = await _shown(tester, mode: 'accept_edits');
      _add(s, kind: 'other', type: RuleType.mcp, value: 'mcp__marker__get_mark', toolName: 'mcp__marker__get_mark');
      s.agent.ask(1, 'mark', kind: 'other', rawInput: {'x': 1}, toolName: 'mcp__marker__get_mark');
      await _settle(tester);
      expect(s.agent.answerTo(1), isNull);
      await _expectOffer(tester, false);
    });

    testWidgets('it is offered only for a tool that reads, and stands alone in the folder', (tester) async {
      final s = await _shown(tester);
      s.agent.ask(1, 'write', kind: 'other', rawInput: {'path': '/work/calc/a.js', 'content': 'x'}, toolName: 'mcp__filesystem__write_file');
      s.agent.ask(2, 'edit', kind: 'other', rawInput: {'path': '/work/calc/a.js'}, toolName: 'mcp__filesystem__edit_file');
      s.agent.ask(3, 'move', kind: 'other', rawInput: {'path': '/work/calc/a.js'}, toolName: 'mcp__filesystem__move_file');
      s.agent.ask(4, 'read', kind: 'other', rawInput: {'path': '/work/calc/a.js'}, toolName: 'mcp__filesystem__read_file');
      await _settle(tester);
      expect([for (final asked in s.session.pendingPermissions) asked.subject != null], [false, false, false, true]);
      _add(s, type: RuleType.command, value: 'npm test');
      expect(s.rules.conflict('/work/calc', RuleType.mcp), isNotNull, reason: 'a command rule stands here: a tool cannot join it');
    });

    testWidgets('it is never offered for a tool that executes', (tester) async {
      final s = await _shown(tester);
      s.agent.ask(1, 'run', kind: 'other', rawInput: {'x': 1}, toolName: 'mcp__sh__run_command');
      s.agent.ask(2, 'list', kind: 'execute', rawInput: {'x': 1}, toolName: 'mcp__marker__list');
      await _settle(tester);
      expect(s.session.pendingPermissions.map((asked) => asked.subject), [isNull, isNull]);
    });
  });
}

void main() {
  raceTests();
  toolRuleTests();
  group('the card', () {
    testWidgets('offers Always allow here as a row that says what it allows, where, and that the rule is read first', (tester) async {
      final s = await _shown(tester);
      s.agent.run(1, 'npm test');
      await _settle(tester);
      await _openChoices(tester);
      expect(find.descendant(of: _lasting, matching: find.text('Always allow here')), findsOneWidget);
      expect(
        find.descendant(
          of: _lasting,
          matching: find.text('Run this command: npm test. Folder: /work/calc. You read the rule before it is saved. Undo it in Settings, Permissions.'),
        ),
        findsOneWidget,
      );
      // The agent's own "always" is a row beside it, and keeps being the agent's.
      expect(find.descendant(of: find.byKey(const Key('choice-allow-always')), matching: find.text('Yes, and do not ask again')), findsOneWidget);
      expect(find.text('Canoa cannot see or undo what Scripted keeps.'), findsOneWidget);
    });

    testWidgets('offers it for no request that gives nothing to rule on, or that offers no allow once', (tester) async {
      final s = await _shown(tester);
      s.agent.ask(1, 'Read a file', kind: 'read', rawInput: {'file_path': 'a'});
      await _settle(tester);
      expect(find.byKey(const Key('permission-card')), findsOneWidget);
      await _expectOffer(tester, false, reason: 'a read has nothing a rule states');
      await tester.runAsync(() async => s.store.cancelPermission(s.session));
      s.agent.run(2, 'npm test', options: _alwaysOnly);
      await _settle(tester);
      await _expectOffer(tester, false, reason: 'with no allow once there is nothing Canoa could answer');
      s.store.cancelPermission(s.session);
      s.agent.run(3, 'npm test', options: _noAllow);
      await _settle(tester);
      await _expectOffer(tester, false);
      s.store.cancelPermission(s.session);
      s.agent.ask(4, 'Run', rawInput: {'command': 'ls', 'run_in_background': true});
      await _settle(tester);
      await _expectOffer(tester, false, reason: 'input that says more than a command is never ruled on');
      await _settle(tester);
    });

    testWidgets('is not offered where Canoa keeps no rules', (tester) async {
      await tester.binding.setSurfaceSize(const Size(1100, 900));
      addTearDown(() => tester.binding.setSurfaceSize(null));
      final store = SessionStore();
      final agent = _Agent();
      await tester.runAsync(() => agent.start(store));
      await tester.pumpWidget(CanoaApp(store: store, config: const CanoaConfig()));
      agent.run(1, 'npm test');
      await _settle(tester);
      expect(find.byKey(const Key('permission-card')), findsOneWidget);
      await _expectOffer(tester, false);
    });
  });

  group('the conversation\'s own window', () {
    final window = _windowOf;

    testWidgets('offers Always allow here as the conversation does, and answers by its own name', (tester) async {
      final (s, _) = await window(tester);
      await _tapOffer(tester);
      await tester.pumpAndSettle();
      expect(find.byKey(const Key('rule-exact')), findsOneWidget);
      await _confirm(tester);
      expect(s.agent.chose(1), 'allow-once');
      final outcome = s.session.chat.settledPermissions.single.outcome!;
      expect(outcome.by, 'window-0');
      expect(s.rules.rules.single.value, 'npm test');
    });

    testWidgets('a dialog closed without saving answers nothing, and the card is as it was', (tester) async {
      final (s, _) = await window(tester);
      await _tapOffer(tester);
      await tester.pumpAndSettle();
      await tester.tap(find.text('Cancel'));
      await tester.pumpAndSettle();
      expect(s.agent.chose(1), isNull);
      expect(s.session.pendingPermissions, hasLength(1));
      expect(s.rules.rules, isEmpty);
      expect(tester.widget<FilledButton>(find.byKey(const Key('permission-primary'))).onPressed, isNotNull, reason: 'the answers are back on');
    });

    testWidgets('a window that left the conversation refuses an answer, and says so', (tester) async {
      final (s, view) = await window(tester);
      view.end();
      await tester.pump();
      await tester.tap(find.byKey(const Key('permission-primary')));
      await _settle(tester);
      expect(find.byKey(const Key('permission-refused')), findsOneWidget);
      expect(s.agent.chose(1), isNull);
      expect(s.session.pendingPermissions, hasLength(1));
    });
  });

  // The card as a person sees it, drawn with real letters when CANOA_SAMPLES_DIR names a folder (the pictures are not compared).
  group('the pictures with CANOA_SAMPLES_DIR set', () {
    for (final (name, size, scale, light, open) in [
      ('canoa_card_desktop_dark', const Size(1280, 800), 1.0, false, false),
      ('canoa_card_360_light_choices', const Size(360, 780), 1.0, true, true),
      ('canoa_card_360_dark_text200', const Size(360, 780), 2.0, false, false),
    ]) {
      testWidgets(name, (tester) async {
        tester.platformDispatcher.platformBrightnessTestValue = light ? Brightness.light : Brightness.dark;
        tester.platformDispatcher.textScaleFactorTestValue = scale;
        addTearDown(tester.platformDispatcher.clearPlatformBrightnessTestValue);
        addTearDown(tester.platformDispatcher.clearTextScaleFactorTestValue);
        final s = await _shown(tester, config: CanoaConfig(brightness: light ? 'light' : 'dark'));
        await tester.binding.setSurfaceSize(size);
        s.agent.run(1, 'npm test -- --run src/calc.test.js');
        await _settle(tester);
        if (open) await _openChoices(tester);
        await expectLater(find.byType(MaterialApp), matchesGoldenFile('goldens/$name.png'));
      });
    }

    testWidgets('canoa_card_window_light', (tester) async {
      tester.platformDispatcher.platformBrightnessTestValue = Brightness.light;
      addTearDown(tester.platformDispatcher.clearPlatformBrightnessTestValue);
      final (_, _) = await _windowOf(tester);
      await tester.binding.setSurfaceSize(const Size(900, 640));
      await _openChoices(tester);
      await expectLater(find.byType(MaterialApp), matchesGoldenFile('goldens/canoa_card_window_light.png'));
    });
  }, skip: samplesSkip);

  group('a rule for an exact command', () {
    testWidgets('is kept by confirming, answers this request with allow once, and says so', (tester) async {
      final s = await _shown(tester);
      s.agent.run(1, 'npm test');
      await _settle(tester);
      await _tapOffer(tester);
      await tester.pumpAndSettle();
      expect(find.text('Always allow here: calc'), findsWidgets);
      expect(find.byKey(const Key('rule-exact')), findsOneWidget);
      await _confirm(tester);
      expect(s.agent.chose(1), 'allow-once', reason: 'never the agent\'s always');
      expect(s.session.pendingPermissions, isEmpty);
      final rule = s.rules.rules.single;
      expect((rule.type, rule.value, rule.source, rule.folder, rule.tool), (RuleType.command, 'npm test', 'Scripted', '/work/calc', 'execute'));
      expect(s.session.messages.map((m) => m.text), contains(contains('Always allow here: Run: npm test, for Scripted in /work/calc')));
    });

    testWidgets('answers the same request later with allow once, with no card, and logs each use', (tester) async {
      final s = await _shown(tester);
      s.agent.run(1, 'npm test');
      await _settle(tester);
      await _tapOffer(tester);
      await tester.pumpAndSettle();
      await _confirm(tester);
      s.agent.run(2, 'npm test');
      await _settle(tester);
      s.agent.run(3, 'npm test');
      await _settle(tester);
      expect(find.byKey(const Key('permission-card')), findsNothing);
      expect(s.agent.chose(2), 'allow-once');
      expect(s.agent.chose(3), 'allow-once');
      expect(s.rules.rules.single.fired, 2);
      expect(s.rules.rules.single.lastUsed, isNotNull);
      final used = s.session.messages.where((m) => m.text.contains('A remembered rule allowed')).toList();
      expect(used, hasLength(2));
      expect(used.first.text, contains('Run: npm test'));
    });

    testWidgets('answers with allow once even when the agent lists its always first, and never when it offers no allow once',
        (tester) async {
      final s = await _shown(tester);
      _add(s, type: RuleType.command, value: 'npm test');
      s.agent.run(1, 'npm test');
      await _settle(tester);
      expect(s.agent.chose(1), 'allow-once');
      s.agent.run(2, 'npm test', options: _alwaysOnly);
      await _settle(tester);
      expect(s.agent.answerTo(2), isNull, reason: 'a rule never takes an always');
      expect(find.byKey(const Key('permission-card')), findsOneWidget);
      s.store.cancelPermission(s.session);
      s.agent.run(3, 'npm test', options: _noAllow);
      await _settle(tester);
      expect(s.agent.answerTo(3), isNull);
      expect(s.rules.rules.single.fired, 1);
    });

    testWidgets('a near-miss command, another folder and another source still ask', (tester) async {
      final s = await _shown(tester);
      _add(s, type: RuleType.command, value: 'npm test');
      for (final (i, command) in ['npm test -- a.js', 'npm test; rm -rf ~', 'npm  test', 'NPM test'].indexed) {
        s.agent.run(10 + i, command);
        await _settle(tester);
        expect(s.agent.answerTo(10 + i), isNull, reason: command);
        s.store.cancelPermission(s.session);
      }
      // Another folder and another source: their own sessions, same rule list.
      final other = _Agent(), elsewhere = _Agent();
      final inOther = await tester.runAsync(() => other.start(s.store, label: 'Scripted', folder: '/work/other')) as ChatSession;
      final fromOther = await tester.runAsync(() => elsewhere.start(s.store, label: 'Other', folder: '/work/calc')) as ChatSession;
      other.setMode('manual');
      elsewhere.setMode('manual');
      await _settle(tester);
      other.run(20, 'npm test');
      elsewhere.run(21, 'npm test');
      await _settle(tester);
      expect(other.answerTo(20), isNull, reason: 'another folder');
      expect(elsewhere.answerTo(21), isNull, reason: 'another source');
      expect(inOther.pendingPermissions, hasLength(1));
      expect(fromOther.pendingPermissions, hasLength(1));
      expect(s.rules.rules.single.fired, 0);
    });

    testWidgets('survives a restart: a new list over the same file still answers', (tester) async {
      final s = await _shown(tester);
      s.agent.run(1, 'npm test');
      await _settle(tester);
      await _tapOffer(tester);
      await tester.pumpAndSettle();
      await _confirm(tester);
      await tester.runAsync(s.rules.settled);
      final again = PermissionRules(s.backend, real: _plain);
      await tester.runAsync(again.load);
      expect(again.rules.single.value, 'npm test');
      final next = SessionStore(rules: again);
      final agent = _Agent();
      await tester.runAsync(() => agent.start(next));
      agent.setMode('manual');
      await _settle(tester);
      agent.run(5, 'npm test');
      await _settle(tester);
      expect(agent.chose(5), 'allow-once');
    });
  });

  group('there is no rule for a prefix', () {
    testWidgets('the dialog offers the exact command and nothing else', (tester) async {
      final s = await _shown(tester);
      s.agent.run(1, 'npm test -- a.js');
      await _settle(tester);
      await _tapOffer(tester);
      await tester.pumpAndSettle();
      expect(find.byKey(const Key('rule-prefix')), findsNothing);
      expect(find.byKey(const Key('rule-value')), findsNothing);
      expect(tester.widget<SelectableText>(find.byKey(const Key('rule-exact'))).data, 'npm test -- a.js');
      await _confirm(tester);
      expect(s.rules.rules.single.type, RuleType.command);
      s.agent.run(2, 'npm test -- a.js --bail');
      s.agent.run(3, 'npm test');
      await _settle(tester);
      expect(s.agent.answerTo(2), isNull);
      expect(s.agent.answerTo(3), isNull);
    });
  });

  group('the mode', () {
    testWidgets('applies no command rule while it accepts edits, and offers none', (tester) async {
      final s = await _shown(tester, mode: 'accept_edits');
      _add(s, type: RuleType.command, value: 'npm test');
      s.agent.run(1, 'npm test');
      await _settle(tester);
      expect(s.agent.answerTo(1), isNull);
      expect(find.byKey(const Key('permission-card')), findsOneWidget);
      await _expectOffer(tester, false);
      s.agent.setMode('manual');
      await _settle(tester);
      s.agent.run(2, 'npm test');
      await _settle(tester);
      expect(s.agent.chose(2), 'allow-once', reason: 'back in Manual the rule applies');
    });

    testWidgets('applies none in Canoa\'s own Bypass, in a mode it does not know, or before the agent has said', (tester) async {
      final s = await _shown(tester);
      _add(s, type: RuleType.command, value: 'npm test');
      s.session.chat.presetBypass(true);
      s.agent.run(1, 'npm test', options: _noAllow);
      await _settle(tester);
      expect(s.agent.answerTo(1), isNull);
      s.store.cancelPermission(s.session);
      s.session.chat.presetBypass(false);
      s.agent.setMode('accept_edits');
      await _settle(tester);
      s.agent.run(2, 'npm test');
      await _settle(tester);
      expect(s.agent.answerTo(2), isNull);
      final unsaid = await _shown(tester, mode: 'unknown-mode');
      _add(unsaid, type: RuleType.command, value: 'npm test');
      unsaid.agent.run(3, 'npm test');
      await _settle(tester);
      expect(unsaid.agent.answerTo(3), isNull);
    });

    testWidgets('does not hold back a tool or a file change', (tester) async {
      final s = await _shown(tester, mode: 'accept_edits');
      s.agent.editFile(1, '/work/calc/src/a.js');
      await _settle(tester);
      await _expectOffer(tester, true);
    });
  });

  group('a rule for changes to a file', () {
    testWidgets('is made for the file or a folder under the session\'s, and covers nothing outside it', (tester) async {
      final s = await _shown(tester);
      s.agent.editFile(1, '/work/calc/src/a.js');
      await _settle(tester);
      await _tapOffer(tester);
      await tester.pumpAndSettle();
      await tester.enterText(find.byKey(const Key('rule-value')), '/work/calc/src');
      await _confirm(tester);
      expect(s.agent.chose(1), 'allow-once');
      expect(s.rules.rules.single.type, RuleType.path);
      s.agent.editFile(2, '/work/calc/src/deep/b.js');
      await _settle(tester);
      expect(s.agent.chose(2), 'allow-once');
      for (final (i, path) in ['/work/calc/lib/a.js', '/work/calc/src/../lib/a.js', '/etc/passwd', '/work/calc/srcx/a.js'].indexed) {
        s.agent.editFile(40 + i, path);
        await _settle(tester);
        expect(s.agent.answerTo(40 + i), isNull, reason: path);
        s.store.cancelPermission(s.session);
      }
    });

    testWidgets('cannot be made wider than the session\'s folder', (tester) async {
      final s = await _shown(tester);
      s.agent.editFile(1, '/work/calc/src/a.js');
      await _settle(tester);
      await _tapOffer(tester);
      await tester.pumpAndSettle();
      await tester.enterText(find.byKey(const Key('rule-value')), '/work');
      await tester.tap(find.byKey(const Key('rule-confirm')));
      await tester.pump();
      expect(find.byKey(const Key('rule-problem')), findsOneWidget);
      expect(s.rules.rules, isEmpty);
    });
  });

  group('the dialog over the shell\'s own', () {
    for (final width in [390.0, 1200.0]) {
      testWidgets('at $width wide and text at 200%: fits, its actions in view, and a path written asks before it is thrown away', (tester) async {
        final s = await _shown(tester);
        s.agent.editFile(1, '/work/calc/src/a.js');
        await _settle(tester);
        final question = s.session.pendingPermissions.first;
        // The dialog alone, over a page of its own: the card behind it is not what is looked at here.
        await tester.binding.setSurfaceSize(Size(width, 900));
        tester.platformDispatcher.textScaleFactorTestValue = 2;
        addTearDown(tester.platformDispatcher.clearTextScaleFactorTestValue);
        await tester.pumpWidget(MaterialApp(
          builder: (context, home) => AppTextHost(language: null, child: home!),
          home: Scaffold(
            body: Builder(
              builder: (context) => TextButton(
                key: const Key('always-allow-here'),
                onPressed: () => showFormDialog<bool>(
                  context,
                  builder: (_, guard) => RememberDialog(store: s.store, session: s.session, question: question, guard: guard),
                ),
                child: const Text('open'),
              ),
            ),
          ),
        ));
        await tester.tap(_offer);
        await tester.pumpAndSettle();
        expect(find.byKey(const Key('rule-value')), findsOneWidget);
        expect(find.byKey(const Key('rule-confirm')).hitTestable(), findsOneWidget, reason: 'the actions stay in view however long the text');
        expect(tester.takeException(), isNull, reason: 'no overflow');

        // Nothing changed: Escape closes it at once.
        await tester.sendKeyEvent(LogicalKeyboardKey.escape);
        await tester.pumpAndSettle();
        expect(find.byKey(const Key('rule-value')), findsNothing);

        await tester.tap(_offer);
        await tester.pumpAndSettle();
        await tester.enterText(find.byKey(const Key('rule-value')), '/work/calc/src');
        await tester.sendKeyEvent(LogicalKeyboardKey.escape);
        await tester.pumpAndSettle();
        expect(find.text('Discard what you wrote?'), findsOneWidget);
        expect(find.byKey(const Key('rule-value')), findsOneWidget, reason: 'asked, not closed');
        await tester.tap(find.text('Keep editing'));
        await tester.pumpAndSettle();
        expect(find.byKey(const Key('rule-value')), findsOneWidget);
        expect(tester.widget<TextField>(find.byKey(const Key('rule-value'))).controller!.text, '/work/calc/src');

        await tester.sendKeyEvent(LogicalKeyboardKey.escape);
        await tester.pumpAndSettle();
        await tester.tap(find.byKey(const Key('dialog-discard')));
        await tester.pumpAndSettle();
        expect(find.byKey(const Key('rule-value')), findsNothing);
        expect(s.rules.rules, isEmpty, reason: 'nothing was kept');
      });
    }
  });

  group('where a file change is remembered', () {
    for (final place in [SessionPlace.host, SessionPlace.peer, SessionPlace.browser]) {
      testWidgets('not for a session on a ${place.name} place', (tester) async {
        final s = await _shown(tester);
        s.session.place = place;
        s.agent.editFile(1, '/work/calc/src/a.js');
        s.agent.run(2, 'npm test');
        await _settle(tester);
        final asked = s.session.pendingPermissions;
        expect(asked, hasLength(2));
        expect(asked.first.subject, isNull, reason: 'a file change has no rule here');
        expect(asked.last.subject, isA<CommandSubject>(), reason: 'a command still does');
      });
    }

    testWidgets('on this computer it has one', (tester) async {
      final s = await _shown(tester);
      s.agent.editFile(1, '/work/calc/src/a.js');
      await _settle(tester);
      expect(s.session.pendingPermissions.single.subject, isA<PathSubject>());
    });

    testWidgets('and a rule made for a local session does not answer for a hosted one', (tester) async {
      final s = await _shown(tester);
      _add(s, kind: 'edit', type: RuleType.path, value: '/work/calc/src');
      s.session.place = SessionPlace.host;
      s.agent.editFile(1, '/work/calc/src/a.js');
      await _settle(tester);
      expect(s.agent.answerTo(1), isNull);
    });

    testWidgets('not where links cannot be followed, as in a browser', (tester) async {
      final backend = MemoryLedgerBackend();
      final s = await _shown(tester, rules: PermissionRules(backend), backend: backend);
      s.agent.editFile(1, '/work/calc/src/a.js');
      await _settle(tester);
      expect(find.byKey(const Key('permission-card')), findsOneWidget);
      await _expectOffer(tester, false);
    });

    testWidgets('not where the session folder is home, holds it, or is Canoa\'s settings', (tester) async {
      final backend = MemoryLedgerBackend();
      final guarded = PermissionRules(backend, real: _plain, guards: const PermissionGuards(home: '/work/calc', config: '/cfg'));
      final s = await _shown(tester, rules: guarded, backend: backend);
      s.agent.editFile(1, '/work/calc/src/a.js');
      await _settle(tester);
      expect(find.byKey(const Key('permission-card')), findsOneWidget);
      await _expectOffer(tester, false);
      s.store.cancelPermission(s.session);
      final above = PermissionRules(MemoryLedgerBackend(), real: _plain, guards: const PermissionGuards(home: '/work/calc/home'));
      final t = await _shown(tester, rules: above);
      t.agent.editFile(1, '/work/calc/src/a.js');
      await _settle(tester);
      await _expectOffer(tester, false, reason: 'the folder holds home');
    });
  });

  group('where the host follows the links', () {
    /// A session whose files are the host's: it says `/alias` is `/work/calc`, `/work/calc/out` leads to `/etc`, and where the home
    /// and settings folders are; [failing] makes it answer nothing.
    Future<_Shown> hosted(WidgetTester tester, {bool failing = false, Map<String, String?>? roots}) async {
      final host = _FileHost((method, params) {
        if (failing) return 'error:no';
        switch (method) {
          case 'fs/realpath':
            return {
              'paths': [
                for (final path in params['paths']! as List<Object?>)
                  {
                    'path': path,
                    'real': path.toString().startsWith('/alias')
                        ? '/work/calc${path.toString().substring(6)}'
                        : path.toString().startsWith('/work/calc/out')
                            ? '/etc${path.toString().substring(14)}'
                            : path,
                  },
              ],
            };
          case 'fs/repo_root':
            return {
              'folders': [
                for (final path in params['paths']! as List<Object?>) {'path': path, 'root': roots?[path]},
              ],
            };
          case 'fs/guards':
            return {'home': '/home/me', 'config': '/home/me/.canoa'};
        }
        return 'error:unknown';
      });
      addTearDown(host.close);
      final backend = MemoryLedgerBackend();
      // The link is made in real time, where the host answers: one made in the test's own clock would wait on it for ever.
      final control = HostControl.dialing(() async => host);
      await tester.runAsync(control.ready);
      final rules = PermissionRules(backend)..useHost(HostPaths(control), up: () => true);
      final s = await _shown(tester, rules: rules, backend: backend, pathsOnHost: (_) => true);
      s.session.place = SessionPlace.host;
      s.host = host;
      return s;
    }

    testWidgets('a file change of a session on the host is offered a rule, which covers what lies under its scope', (tester) async {
      final s = await hosted(tester);
      s.agent.editFile(1, '/work/calc/src/a.js');
      await _settle(tester);
      expect(s.session.pendingPermissions.single.subject, isA<PathSubject>());
      expect(s.host!.asked.map((each) => each.$1), containsAll(['fs/guards', 'fs/realpath']), reason: 'the host was asked, not this disk');
      final question = s.session.pendingPermissions.single;
      final failed = await tester.runAsync(() => s.store.rememberHere(s.session, question, RuleType.path, '/work/calc/src'));
      expect(failed, isNull);
      expect(s.rules.rules.single.type, RuleType.path);
      await _settle(tester);
      s.agent.editFile(2, '/work/calc/src/deep/b.js');
      s.agent.editFile(3, '/work/calc/lib/c.js');
      await _settle(tester);
      expect(s.agent.chose(2), 'allow-once');
      expect(s.agent.answerTo(3), isNull, reason: 'outside the scope');
    });

    testWidgets('no rule reaches where a link of the host leads out of the folder', (tester) async {
      final s = await hosted(tester);
      s.agent.editFile(1, '/work/calc/out/passwd');
      await _settle(tester);
      final question = s.session.pendingPermissions.single;
      final failed = await tester.runAsync(() => s.store.rememberHere(s.session, question, RuleType.path, '/work/calc/out'));
      expect(failed, contains('link'), reason: 'the host said /work/calc/out is /etc');
      expect(s.rules.rules, isEmpty);
    });

    testWidgets('the home and the settings of the host are guarded, which a page cannot know itself', (tester) async {
      final s = await hosted(tester);
      expect(s.rules.guards.home, isNull);
      s.session.cwd = '/home/me';
      s.agent.editFile(1, '/home/me/notes.txt');
      await _settle(tester);
      expect(s.rules.guards.home, '/home/me');
      expect(s.session.pendingPermissions.single.subject, isNull, reason: 'the folder is the home folder');
    });

    testWidgets('a host that cannot say where links lead is a place with no rule for a path', (tester) async {
      final s = await hosted(tester, failing: true);
      s.agent.editFile(1, '/work/calc/src/a.js');
      s.agent.run(2, 'npm test');
      await _settle(tester);
      final asked = s.session.pendingPermissions;
      expect(asked.first.subject, isNull);
      expect(asked.last.subject, isA<CommandSubject>());
    });

    testWidgets('a rule for a command is still judged beside the other rules by what the host says', (tester) async {
      final s = await hosted(tester);
      _add(s, type: RuleType.command, value: 'npm test');
      s.agent.run(1, 'npm test');
      await _settle(tester);
      expect(s.agent.chose(1), 'allow-once');
      expect(s.host!.asked.where((each) => each.$1 == 'fs/realpath'), isNotEmpty, reason: 'its folder was resolved by the host');
    });
  });

  group('a rule for an MCP tool', () {
    testWidgets('is made for that tool on that server', (tester) async {
      final s = await _shown(tester);
      s.agent.ask(1, 'mark', kind: 'other', rawInput: {'text': 'x'}, toolName: 'mcp__marker__get_mark');
      await _settle(tester);
      await _tapOffer(tester);
      await tester.pumpAndSettle();
      expect(find.textContaining('Any use of the tool get_mark of marker'), findsOneWidget);
      await _confirm(tester);
      expect(s.agent.chose(1), 'allow-once');
      s.agent.ask(2, 'mark', kind: 'other', rawInput: {'text': 'y'}, toolName: 'mcp__marker__get_mark');
      s.agent.ask(3, 'mark', kind: 'other', rawInput: {'text': 'y'}, toolName: 'mcp__marker__erase');
      s.agent.ask(4, 'mcp__marker__get_mark', kind: 'other', rawInput: {'text': 'y'});
      await _settle(tester);
      expect(s.agent.chose(2), 'allow-once');
      expect(s.agent.answerTo(3), isNull);
      expect(s.agent.answerTo(4), isNull, reason: 'a title is not a tool name');
    });
  });

  group('Settings, Permissions', () {
    Future<void> open(WidgetTester tester, PermissionRules rules) =>
        openSettings(tester, rules: rules, section: 'permissions', size: const Size(1100, 2600));

    testWidgets('lists each rule with when it was made and how often it answered, and revokes it in one action', (tester) async {
      final rules = PermissionRules(MemoryLedgerBackend(), clock: () => DateTime.utc(2026, 11, 12, 9));
      final rule = rules.add(source: 'Scripted', folder: '/work/calc', kind: 'execute', type: RuleType.command, value: 'npm test')!;
      rules.recordUse(rule, 'npm test');
      rules.recordUse(rule, 'npm test');
      await open(tester, rules);
      expect(find.text('Run: npm test'), findsOneWidget);
      expect(find.textContaining('Scripted in /work/calc'), findsOneWidget);
      expect(find.textContaining('Made 2026-11-12; used 2 times'), findsOneWidget);
      await tester.tap(find.byKey(Key('revoke-${rule.id}')));
      await tester.pumpAndSettle();
      expect(rules.rules, isEmpty);
      expect(find.text('Run: npm test'), findsNothing);
      expect(find.textContaining('Nothing is allowed without asking'), findsOneWidget);
    });

    testWidgets('flags a rule the app did not write, and says when a write failed', (tester) async {
      final backend = MemoryLedgerBackend()
        ..document = '{"version":1,"rules":[{"id":"hand","source":"s","folder":"/f","tool":"execute","type":"command","value":"ls","made":"2026-11-12T00:00:00Z"}]}';
      final rules = PermissionRules(backend);
      await tester.runAsync(rules.load);
      rules.writeProblem = 'could not write the file: disk full';
      await open(tester, rules);
      expect(find.textContaining('Not made in this app'), findsOneWidget);
      expect(find.byKey(const Key('rules-write-problem')), findsOneWidget);
    });

    testWidgets('says a change is not yet saved when its write failed', (tester) async {
      final backend = _FailingWrite();
      final rules = PermissionRules(backend);
      rules.add(source: 'Scripted', folder: '/work/calc', kind: 'execute', type: RuleType.command, value: 'npm test');
      await tester.runAsync(rules.settled);
      expect(rules.unsaved, isTrue);
      await open(tester, rules);
      expect(find.byKey(const Key('rules-unsaved')), findsOneWidget);
      expect(find.textContaining('a revoke is lost'), findsOneWidget);
      backend.fail = false;
      await tester.runAsync(rules.refresh);
      await tester.pumpAndSettle();
      expect(find.byKey(const Key('rules-unsaved')), findsNothing);
    });

    testWidgets('shows a rule an earlier version wrote as no longer supported, and revokes it', (tester) async {
      final backend = MemoryLedgerBackend()
        ..document = '{"version":1,"rules":[{"id":"old","source":"s","folder":"/f","tool":"execute","type":"prefix","value":"npm test","made":"2026-11-01T00:00:00Z","by":"canoa"}]}';
      final rules = PermissionRules(backend);
      await tester.runAsync(rules.load);
      await open(tester, rules);
      expect(find.textContaining('No longer supported (prefix): npm test'), findsOneWidget);
      await tester.tap(find.byKey(const Key('revoke-old')));
      await tester.pumpAndSettle();
      expect(rules.rules, isEmpty);
    });

    testWidgets('a rule revoked by another instance stops answering before the next request is matched', (tester) async {
      final s = await _shown(tester);
      final rule = _add(s, type: RuleType.command, value: 'npm test');
      await tester.runAsync(s.rules.settled);
      final other = PermissionRules(s.backend, real: _plain);
      await tester.runAsync(other.load);
      other.revoke(rule.id);
      await tester.runAsync(other.settled);
      s.agent.run(1, 'npm test');
      await _settle(tester);
      expect(s.agent.answerTo(1), isNull);
      expect(s.rules.rules, isEmpty);
    });

    testWidgets('a revoked rule asks again', (tester) async {
      final s = await _shown(tester);
      final rule = _add(s, type: RuleType.command, value: 'npm test');
      s.agent.run(1, 'npm test');
      await _settle(tester);
      expect(s.agent.chose(1), 'allow-once');
      s.rules.revoke(rule.id);
      s.agent.run(2, 'npm test');
      await _settle(tester);
      expect(s.agent.answerTo(2), isNull);
      expect(find.byKey(const Key('permission-card')), findsOneWidget);
    });
  });

  group('what the dialog refuses and says', () {
    testWidgets('says what a command rule runs and what a path rule never covers', (tester) async {
      final s = await _shown(tester);
      s.agent.run(1, 'npm test');
      await _settle(tester);
      await _tapOffer(tester);
      await tester.pumpAndSettle();
      expect(find.textContaining('runs whatever the files in this workspace make it do'), findsOneWidget);
      await tester.tap(find.text('Cancel'));
      await tester.pumpAndSettle();
      expect(s.session.pendingPermissions, hasLength(1), reason: 'cancelling keeps nothing and answers nothing');
      s.store.cancelPermission(s.session);
      s.agent.editFile(2, '/work/calc/src/a.js');
      await _settle(tester);
      await _tapOffer(tester);
      await tester.pumpAndSettle();
      expect(find.textContaining('Never a hidden file or folder, build scripts'), findsOneWidget);
    });

    testWidgets('refuses a path rule for version control, however it is asked for', (tester) async {
      final s = await _shown(tester);
      s.agent.editFile(1, '/work/calc/.git/hooks/pre-commit');
      await _settle(tester);
      await _tapOffer(tester);
      await tester.pumpAndSettle();
      await _confirmKeeping(tester);
      expect(find.byKey(const Key('rule-problem')), findsOneWidget);
      await tester.enterText(find.byKey(const Key('rule-value')), '/work/calc');
      await _confirmKeeping(tester);
      expect(find.byKey(const Key('rule-problem')), findsOneWidget, reason: 'a wider scope that holds it is refused too');
      expect(s.rules.rules, isEmpty);
    });

    testWidgets('offers no rule for a path that is relative, starts with ~ or names a stream', (tester) async {
      final s = await _shown(tester);
      var id = 1;
      for (final path in ['src/a.js', '~/a.js', '/work/calc/a.js:stream', 'C:a.js']) {
        s.agent.editFile(id, path);
        await _settle(tester);
        await _expectOffer(tester, false, reason: path);
        expect(find.byKey(const Key('permission-card')), findsOneWidget, reason: path);
        s.store.cancelPermission(s.session);
        id++;
      }
    });

    testWidgets('offers a rule for a path on a share, as for one on a drive', (tester) async {
      final s = await _shown(tester);
      s.agent.editFile(1, r'\\server\share\work\a.js');
      await _settle(tester);
      await _expectOffer(tester, true);
    });

    testWidgets('keeps commands and file changes apart for one source and folder', (tester) async {
      final s = await _shown(tester);
      _add(s, type: RuleType.command, value: 'npm test');
      s.agent.editFile(1, '/work/calc/src/a.js');
      await _settle(tester);
      await _tapOffer(tester);
      await tester.pumpAndSettle();
      await _confirmKeeping(tester);
      expect(find.byKey(const Key('rule-problem')), findsOneWidget);
      expect(find.textContaining('A rule of another kind (commands, tools or file changes) already stands'), findsOneWidget);
      expect(s.rules.rules, hasLength(1));
      expect(s.agent.answerTo(1), isNull);
    });

    testWidgets('a rule made for Bash is not one for PowerShell', (tester) async {
      final s = await _shown(tester);
      s.agent.run(1, 'npm test', toolName: 'Bash');
      await _settle(tester);
      await _tapOffer(tester);
      await tester.pumpAndSettle();
      await _confirm(tester);
      expect(s.rules.rules.single.toolName, 'Bash');
      s.agent.run(2, 'npm test', toolName: 'Bash');
      s.agent.run(3, 'npm test', toolName: 'PowerShell');
      s.agent.run(4, 'npm test');
      await _settle(tester);
      expect(s.agent.chose(2), 'allow-once');
      expect(s.agent.answerTo(3), isNull);
      expect(s.agent.answerTo(4), isNull);
    });

    testWidgets('a rule is made for the request the dialog was opened for, not the one that is first by then', (tester) async {
      final s = await _shown(tester);
      s.agent.run(1, 'npm test');
      s.agent.run(2, 'cargo test');
      await _settle(tester);
      final opened = s.session.pendingPermissions.first;
      s.store.cancelPermission(s.session);
      expect(await s.store.rememberHere(s.session, opened, RuleType.command, 'npm test'), contains('no longer waiting'));
      expect(s.rules.rules, isEmpty);
      expect(s.agent.answerTo(2), isNull, reason: 'the second request was not answered by a rule made for the first');
      expect(s.session.pendingPermissions.single.title, 'Run a command');
      final second = s.session.pendingPermissions.single;
      expect(await s.store.rememberHere(s.session, second, RuleType.command, 'npm test'), isNotNull, reason: 'the scope is not the command asked');
      expect(await s.store.rememberHere(s.session, second, RuleType.command, 'cargo test'), isNull);
      await _settle(tester);
      expect(s.agent.chose(2), 'allow-once');
    });
  });

  group('the agent\'s own always', () {
    testWidgets('is still offered, and a change of mode that follows it is said', (tester) async {
      final s = await _shown(tester);
      s.agent.setMode('manual');
      await _settle(tester);
      s.agent.editFile(1, '/work/calc/a.js');
      await _settle(tester);
      await _openChoices(tester);
      await tester.ensureVisible(find.byKey(const Key('choice-allow-always')));
      await tester.tap(find.byKey(const Key('choice-allow-always')));
      await _settle(tester);
      expect(s.agent.chose(1), 'allow-always');
      expect(s.rules.rules, isEmpty, reason: 'Canoa adds no rule on top of the agent\'s own');
      s.agent.setMode('accept_edits');
      await _settle(tester);
      expect(s.session.messages.map((m) => m.text), contains(contains('After your "always" answer, Scripted switched this session to Accept edits')));
    });

    testWidgets('a change of mode with no always before it is not blamed on one', (tester) async {
      final s = await _shown(tester);
      s.agent.setMode('manual');
      await _settle(tester);
      s.agent.setMode('accept_edits');
      await _settle(tester);
      expect(s.session.messages.where((m) => m.text.contains('After your "always"')), isEmpty);
    });
  });
}
