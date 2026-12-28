// The permission card in every place a request appears: the conversation, a child's thread, the side chat and the conversation's own
// window draw one layout (Allow once filled beside Deny, the lasting answers as rows under More choices) from one place, so they say
// the same words and answer the same way. Presses, refusals, a subagent's request, an answer given elsewhere, the keyboard, the height and the colours.
import 'dart:io';

import 'package:canoa/acp/client.dart';
import 'package:canoa/chat/child_thread.dart';
import 'package:canoa/chat/session_views.dart';
import 'package:canoa/config/canoa_config.dart';
import 'package:canoa/l10n/app_text.dart';
import 'package:canoa/main.dart';
import 'package:canoa/session_store.dart';
import 'package:canoa/theme/look.dart';
import 'package:coqui_acp/coqui_acp.dart' show AcpSelect;
import 'package:coqui_acp_chat_ui/coqui_acp_chat_ui.dart';
import 'package:flutter/services.dart' show LogicalKeyboardKey;
import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';

import 'fixtures/app_fixture.dart' show chooseSource, finish, newSession, pumpApp, send, settle, until;
import 'fixtures/delegate_host.dart';
import 'fixtures/options_agent.dart';

Future<void> _let(WidgetTester tester) async {
  await tester.runAsync(() => Future<void>.delayed(const Duration(milliseconds: 40)));
  await tester.pump();
  await tester.pump(Duration.zero);
  await tester.pump(const Duration(milliseconds: 300));
}

/// A conversation held by an agent in memory, with a turn running, and the card drawn alone over it as the places draw it.
final class _Scene {
  _Scene(this.store, this.host, this.session);
  final SessionStore store;
  final DelegateHost host;
  final ChatSession session;

  int answers(int id) => host.sent.where((m) => m['id'] == id && m['method'] == null).length;
  int get cancels => host.sentOf('session/cancel').length;
}

Future<_Scene> _scene(WidgetTester tester, {Size size = const Size(1100, 900)}) async {
  await tester.binding.setSurfaceSize(size);
  addTearDown(() => tester.binding.setSurfaceSize(null));
  final store = SessionStore();
  addTearDown(store.dispose);
  final host = DelegateHost();
  final session = await tester.runAsync(() => host.start(store)) as ChatSession;
  host.say(taskNotice('t1', taskEvent('t1', 'WORKING')));
  await tester.runAsync(() => store.sendText('Fix the sums'));
  await _let(tester);
  return _Scene(store, host, session);
}

ThemeData _theme(Brightness brightness) => themeFor(LookId.canoa, brightness);

Widget _app(Widget home, {Brightness brightness = Brightness.dark, double scale = 1}) => MaterialApp(
  debugShowCheckedModeBanner: false,
  theme: _theme(brightness),
  builder: (context, child) => MediaQuery(
    data: MediaQuery.of(context).copyWith(textScaler: TextScaler.linear(scale)),
    child: AppTextHost(language: null, child: child!),
  ),
  home: Scaffold(body: home),
);

/// The card alone at the foot of a page, which redraws as the conversation changes, as the conversation's own page does.
Widget _card(
  _Scene scene, {
  bool Function(dynamic option)? answer,
  bool Function()? cancel,
  Brightness brightness = Brightness.dark,
  double scale = 1,
}) => _app(
  ListenableBuilder(
    listenable: scene.store,
    builder: (context, _) => Column(children: [
      const Expanded(child: Center(child: Text('the conversation'))),
      if (scene.session.pendingPermissions.isNotEmpty)
        SessionPermissionCard(
          store: scene.store,
          session: scene.session,
          answer: answer == null ? null : (option) => answer(option),
          cancel: cancel,
        ),
    ]),
  ),
  brightness: brightness,
  scale: scale,
);

Future<void> _show(WidgetTester tester, _Scene scene, {Widget? card}) async {
  await tester.pumpWidget(card ?? _card(scene));
  await tester.pump();
}

final _primary = find.byKey(const Key('permission-primary'));
final _deny = find.byKey(const Key('permission-deny'));

String _label(Finder button) => (find.descendant(of: button, matching: find.byType(Text)).evaluate().first.widget as Text).data!;

PermissionCard _drawn(WidgetTester tester) => tester.widget<PermissionCard>(find.byType(PermissionCard));

void _isOnceFirst(WidgetTester tester) {
  expect(_drawn(tester).layout, PermissionLayout.onceFirst);
  expect(_label(_primary), 'Allow once');
  expect(find.byKey(const Key('permission-more')), findsOneWidget);
}

void main() {
  group('each place draws the layout', () {
    testWidgets('the conversation', (tester) async {
      final scene = await _scene(tester);
      await tester.pumpWidget(CanoaApp(store: scene.store, config: const CanoaConfig()));
      scene.host.ask(10, 'Edit a.txt');
      await _let(tester);
      _isOnceFirst(tester);
      expect(_label(_deny), 'Deny and stop', reason: 'a refusal of the conversation\'s own request stops its turn');
    });

    testWidgets('a child\'s thread', (tester) async {
      final scene = await _scene(tester);
      scene.host.ask(10, 'Edit a.txt', task: 't1');
      await _let(tester);
      final task = scene.session.tasks['t1']!;
      final thread = ChildThread(task);
      await tester.pumpWidget(_app(
        ListenableBuilder(
          listenable: scene.store,
          builder: (context, _) => ChildThreadBody(store: scene.store, session: scene.session, task: task, thread: thread),
        ),
      ));
      await tester.pump();
      _isOnceFirst(tester);
      expect(find.byKey(const Key('task-asks')), findsOneWidget);
    });

    testWidgets('the side chat', (tester) async {
      final agent = OptionsAgent();
      final store = SessionStore();
      await pumpApp(tester, store, linked: agent.openLink);
      await newSession(tester);
      await chooseSource(tester, 'Scripted');
      await send(tester, 'Fix the failing test');
      await until(tester, () => agent.requests.any((r) => r['method'] == 'session/prompt'), 'the first prompt');
      await send(tester, '/btw which file did you read');
      expect(find.byKey(const Key('side-chat')), findsOneWidget);
      await until(tester, () => agent.requests.where((r) => r['method'] == 'session/prompt').length == 2, 'the side question');
      agent.ask(40, const [
        {'optionId': 'allow-once', 'name': 'Yes', 'kind': 'allow_once'},
        {'optionId': 'reject', 'name': 'No', 'kind': 'reject_once'},
      ]);
      await settle(tester);
      final inside = find.descendant(of: find.byKey(const Key('side-chat')), matching: find.byKey(const Key('permission-card')));
      expect(inside, findsOneWidget);
      expect(_drawn(tester).layout, PermissionLayout.onceFirst);
      expect(find.descendant(of: find.byKey(const Key('side-chat')), matching: find.byKey(const Key('permission-primary'))), findsOneWidget);
      await tester.tap(find.byKey(const Key('side-close')));
      await settle(tester);
      await finish(tester);
    });
  });

  group('the answers', () {
    testWidgets('two presses send one answer', (tester) async {
      final scene = await _scene(tester);
      scene.host.ask(10, 'Edit a.txt');
      await _let(tester);
      await _show(tester, scene);
      await tester.tap(_primary);
      await tester.tap(_primary, warnIfMissed: false);
      await tester.tap(_deny, warnIfMissed: false);
      await _let(tester);
      expect(scene.answers(10), 1);
      expect(scene.host.answerTo(10)?['result'], {'outcome': {'outcome': 'selected', 'optionId': 'allow-once'}});
    });

    testWidgets('two requests alike in a row: the second starts with its answers on', (tester) async {
      final scene = await _scene(tester);
      scene.host.ask(10, 'Edit a.txt');
      scene.host.ask(11, 'Edit a.txt');
      await _let(tester);
      await _show(tester, scene);
      expect(find.text('1 of 2'), findsOneWidget);
      await tester.tap(_primary);
      await _let(tester);
      expect(scene.answers(10), 1);
      expect(scene.answers(11), 0);
      expect(find.byKey(const Key('permission-sending')), findsNothing, reason: 'the second request is not the pressed one');
      expect(tester.widget<FilledButton>(_primary).onPressed, isNotNull);
      await tester.tap(_primary);
      await _let(tester);
      expect(scene.answers(11), 1);
    });

    testWidgets('a press on a request that was just answered elsewhere does not answer the one behind it', (tester) async {
      final scene = await _scene(tester);
      scene.host.ask(10, 'Read a.txt');
      scene.host.ask(11, 'Delete b.txt');
      await _let(tester);
      await _show(tester, scene);
      final first = scene.session.pendingPermissions.first;
      final reject = first.options.firstWhere((o) => o.kind == 'reject_once');
      // Another window answers the first; the screen still shows it when the press lands.
      scene.session.chat.settle(first, AcpSelect(reject.optionId), by: ownerClient);
      await tester.tap(_primary);
      await _let(tester);
      expect(scene.answers(11), 0, reason: 'nobody has seen it yet');
      expect(find.textContaining('b.txt'), findsWidgets);
      expect(tester.widget<FilledButton>(_primary).onPressed, isNotNull);
    });

    testWidgets('answered in the other window while a press is under way: the first answer wins and the card goes', (tester) async {
      final scene = await _scene(tester);
      scene.host.ask(10, 'Edit a.txt');
      await _let(tester);
      final question = scene.session.pendingPermissions.first;
      final reject = question.options.firstWhere((o) => o.kind == 'reject_once');
      await _show(
        tester,
        scene,
        card: _card(scene, answer: (option) {
          // The other window's answer lands between this window's press and the store taking it.
          scene.session.chat.settle(question, AcpSelect(reject.optionId), by: ownerClient);
          return scene.store.choosePermission(scene.session, option, by: 'window-0');
        }),
      );
      await tester.tap(_primary);
      await _let(tester);
      expect(scene.answers(10), 1);
      expect(scene.host.answerTo(10)?['result'], {'outcome': {'outcome': 'selected', 'optionId': 'reject'}});
      expect(find.byType(PermissionCard), findsNothing);
      expect(find.textContaining('did not take the answer'), findsNothing, reason: 'it was answered, by another');
    });

    testWidgets('an answer the agent or the link did not take says so, the card stays, and a second press can answer', (tester) async {
      final scene = await _scene(tester);
      scene.host.ask(10, 'Edit a.txt');
      await _let(tester);
      var refuse = true;
      await _show(
        tester,
        scene,
        card: _card(scene, answer: (option) {
          if (refuse) throw StateError('This view is not attached any more');
          return scene.store.choosePermission(scene.session, option as dynamic);
        }),
      );
      await tester.tap(_primary);
      await _let(tester);
      expect(find.byKey(const Key('permission-refused')), findsOneWidget);
      expect(find.text('Scripted did not take the answer. Try again.'), findsOneWidget);
      expect(find.byType(PermissionCard), findsOneWidget, reason: 'the request still waits');
      expect(scene.answers(10), 0);
      refuse = false;
      await tester.tap(_primary);
      await _let(tester);
      expect(scene.answers(10), 1);
      expect(find.byType(PermissionCard), findsNothing);
    });

    testWidgets('a refusal that took no effect while the request waits is told too', (tester) async {
      final scene = await _scene(tester);
      scene.host.ask(10, 'Edit a.txt');
      await _let(tester);
      await _show(tester, scene, card: _card(scene, answer: (option) => false));
      await tester.tap(_primary);
      await _let(tester);
      expect(find.byKey(const Key('permission-refused')), findsOneWidget);
    });
  });

  group('what Deny does, said truly', () {
    testWidgets('Deny and stop stops the turn, and it does', (tester) async {
      final scene = await _scene(tester);
      scene.host.ask(10, 'Edit a.txt');
      await _let(tester);
      await _show(tester, scene);
      expect(_label(_deny), 'Deny and stop');
      await tester.tap(_deny);
      await _let(tester);
      expect(scene.host.answerTo(10)?['result'], {'outcome': {'outcome': 'selected', 'optionId': 'reject'}});
      expect(scene.cancels, 1, reason: 'the turn was stopped, as the label says');
    });

    testWidgets('a subagent\'s request says plain Deny, and denying it leaves the turn running', (tester) async {
      final scene = await _scene(tester);
      scene.host.ask(10, 'Edit a.txt', task: 't1');
      await _let(tester);
      await _show(tester, scene);
      expect(_label(_deny), 'Deny');
      expect(find.textContaining('Asked by a subagent: Fix the tests (codex)'), findsOneWidget);
      await tester.tap(_deny);
      await _let(tester);
      expect(scene.host.answerTo(10)?['result'], {'outcome': {'outcome': 'selected', 'optionId': 'reject'}});
      expect(scene.cancels, 0);
      expect(scene.session.status, SessionStatus.working);
    });
  });

  group('what is asked', () {
    testWidgets('no allow once: nothing is filled, and the agent\'s always stands as a button by its own name', (tester) async {
      final scene = await _scene(tester);
      scene.host.say({
        'jsonrpc': '2.0', 'id': 10, 'method': 'session/request_permission',
        'params': {
          'sessionId': 's1',
          'toolCall': {'toolCallId': 'p10', 'title': 'Edit a.txt', 'kind': 'edit', 'rawInput': {'file_path': 'a.txt'}},
          'options': [
            {'optionId': 'always', 'name': 'Always yes', 'kind': 'allow_always'},
            {'optionId': 'reject', 'name': 'No', 'kind': 'reject_once'},
          ],
        },
      });
      await _let(tester);
      await _show(tester, scene);
      expect(_primary, findsNothing);
      expect(find.byKey(const Key('answer-allow_always')), findsOneWidget);
      expect(find.text('Always yes'), findsOneWidget);
      expect(find.byKey(const Key('permission-more')), findsNothing, reason: 'nothing is under it');
    });

    testWidgets('a command with no diff shows as lines of text', (tester) async {
      final scene = await _scene(tester);
      scene.host.say({
        'jsonrpc': '2.0', 'id': 10, 'method': 'session/request_permission',
        'params': {
          'sessionId': 's1',
          'toolCall': {'toolCallId': 'p10', 'title': 'Run npm test', 'kind': 'execute', 'rawInput': {'command': 'npm test -- --run src/calc.test.js'}},
          'options': permissionOptions,
        },
      });
      await _let(tester);
      await _show(tester, scene);
      expect(find.byType(DiffView), findsNothing);
      expect(find.descendant(of: find.byKey(const Key('permission-detail')), matching: find.textContaining('npm test -- --run')), findsOneWidget);
      _isOnceFirst(tester);
    });

    testWidgets('a plan keeps its own card', (tester) async {
      final scene = await _scene(tester);
      scene.host.say({
        'jsonrpc': '2.0', 'id': 10, 'method': 'session/request_permission',
        'params': {
          'sessionId': 's1',
          'toolCall': {
            'toolCallId': 'p10', 'kind': 'switch_mode', 'title': 'Approve implementation plan',
            'rawInput': {'plan': '# Plan\n\n- Step one'},
          },
          'options': [
            {'optionId': 'allow', 'name': 'Allow', 'kind': 'allow_once'},
            {'optionId': 'deny', 'name': 'Deny', 'kind': 'reject_once'},
          ],
        },
      });
      await _let(tester);
      await _show(tester, scene);
      expect(find.byType(PermissionCard), findsNothing);
      expect(find.text('Plan approval'), findsOneWidget);
      expect(find.textContaining('Approve plan'), findsOneWidget);
    });
  });

  group('the keyboard alone', () {
    Future<void> tabTo(WidgetTester tester, Key key) async {
      for (var i = 0; i < 20; i++) {
        await tester.sendKeyEvent(LogicalKeyboardKey.tab);
        await tester.pump();
        final at = FocusManager.instance.primaryFocus?.context;
        if (at != null) {
          var found = false;
          at.visitAncestorElements((element) {
            if (element.widget.key == key) {
              found = true;
              return false;
            }
            return true;
          });
          if (found) return;
        }
      }
      fail('the keyboard never reached $key');
    }

    testWidgets('Tab reaches the answers, Enter answers, and More choices opens with Enter and closes with Escape', (tester) async {
      final scene = await _scene(tester);
      scene.host.ask(10, 'Edit a.txt');
      await _let(tester);
      await _show(tester, scene);

      await tabTo(tester, const Key('permission-more'));
      await tester.sendKeyEvent(LogicalKeyboardKey.enter);
      await _let(tester);
      expect(find.byKey(const Key('permission-choices')), findsOneWidget);
      await tester.sendKeyEvent(LogicalKeyboardKey.escape);
      await _let(tester);
      expect(find.byKey(const Key('permission-choices')), findsNothing);

      await tabTo(tester, const Key('permission-primary'));
      await tester.sendKeyEvent(LogicalKeyboardKey.enter);
      await _let(tester);
      expect(scene.host.answerTo(10)?['result'], {'outcome': {'outcome': 'selected', 'optionId': 'allow-once'}});
    });
  });

  group('the height', () {
    for (final (label, size, scale, keyboard) in [
      ('360 x 640', const Size(360, 640), 1.0, 0.0),
      ('360 x 640 with the keyboard open', const Size(360, 640), 1.0, 300.0),
      ('text at 200% at 360 x 640', const Size(360, 640), 2.0, 0.0),
      ('text at 200% at 360 x 640 with the keyboard open', const Size(360, 640), 2.0, 300.0),
    ]) {
      testWidgets('both answers stay in view and the conversation above is not pushed away: $label', (tester) async {
        final scene = await _scene(tester, size: size);
        tester.view.viewInsets = FakeViewPadding(bottom: keyboard * tester.view.devicePixelRatio);
        addTearDown(tester.view.resetViewInsets);
        scene.host.say({
          'jsonrpc': '2.0', 'id': 10, 'method': 'session/request_permission',
          'params': {
            'sessionId': 's1',
            'toolCall': {
              'toolCallId': 'p10', 'title': 'Edit calc.js', 'kind': 'edit', 'rawInput': {'file_path': 'src/calc.js'},
              'content': [
                {
                  'type': 'diff', 'path': 'src/calc.js',
                  'oldText': [for (var i = 0; i < 30; i++) 'const value$i = compute(input, $i) + offset;'].join('\n'),
                  'newText': [for (var i = 0; i < 30; i++) 'const value$i = compute(input, $i, options) + offset + extra;'].join('\n'),
                },
              ],
            },
            'options': permissionOptions,
          },
        });
        await _let(tester);
        await tester.pumpWidget(_app(
          ListenableBuilder(
            listenable: scene.store,
            builder: (context, _) => Column(children: [
              const Expanded(child: Center(key: Key('above'), child: Text('the conversation'))),
              if (scene.session.pendingPermissions.isNotEmpty) SessionPermissionCard(store: scene.store, session: scene.session),
              const SizedBox(height: 64, child: Placeholder(key: Key('composer'))),
            ]),
          ),
          scale: scale,
        ));
        await tester.pump();
        await tester.pump(const Duration(milliseconds: 300));
        expect(tester.takeException(), isNull);
        final window = Offset.zero & Size(size.width, size.height - keyboard);
        for (final key in [_primary, _deny]) {
          final box = tester.getRect(key);
          expect(window.contains(box.topLeft) && window.contains(box.bottomRight - const Offset(1, 1)), isTrue, reason: '$key $box in $window');
        }
        expect(tester.getRect(find.byKey(const Key('above'))).height, greaterThanOrEqualTo(60), reason: 'the conversation keeps a strip above the card');
        expect(tester.getRect(find.byKey(const Key('permission-scroll'))).bottom, lessThanOrEqualTo(window.bottom - 64), reason: 'the card ends above the composer');
        // What is asked scrolls inside the card; the answers do not move with it.
        expect(find.byKey(const Key('permission-asked')), findsOneWidget);
      });
    }
  });

  group('the conversation itself at 360 x 640', () {
    for (final (label, scale, keyboard) in [('', 1.0, 0.0), (' with the keyboard open', 1.0, 300.0), (' at text 200%', 2.0, 0.0), (' at text 200% with the keyboard open', 2.0, 300.0)]) {
      testWidgets('the request\'s answers are in view, nothing overflows$label', (tester) async {
        final scene = await _scene(tester, size: const Size(360, 640));
        tester.view.viewInsets = FakeViewPadding(bottom: keyboard * tester.view.devicePixelRatio);
        addTearDown(tester.view.resetViewInsets);
        tester.platformDispatcher.textScaleFactorTestValue = scale;
        addTearDown(tester.platformDispatcher.clearTextScaleFactorTestValue);
        await tester.pumpWidget(CanoaApp(store: scene.store, config: const CanoaConfig()));
        await _let(tester);
        // At 200% the page's own parts (title, strip, composer) fill the window with no request at all; the card must add nothing to that.
        final before = tester.takeException()?.toString();
        scene.host.ask(10, 'Edit a.txt');
        await _let(tester);
        final after = tester.takeException()?.toString();
        if (before != null) {
          expect(after == null || after == before, isTrue, reason: 'the request adds no overflow to the one the page has: $after');
          return;
        }
        expect(after, isNull, reason: 'no overflow');
        final window = Offset.zero & Size(360, 640 - keyboard);
        for (final key in [_primary, _deny]) {
          final box = tester.getRect(key);
          expect(window.contains(box.topLeft) && window.contains(box.bottomRight - const Offset(1, 1)), isTrue, reason: '$key $box in $window');
          expect(key.hitTestable(), findsOneWidget, reason: '$key can be pressed');
        }
      });
    }
  });

  group('the colours', () {
    for (final id in [LookId.canoa, LookId.terminal]) {
      for (final brightness in Brightness.values) {
        testWidgets('${id.name} ${brightness.name}: the card\'s edge is the look\'s border, and changed lines read at 4.5 to 1', (tester) async {
          final scene = await _scene(tester);
          scene.host.say({
            'jsonrpc': '2.0', 'id': 10, 'method': 'session/request_permission',
            'params': {
              'sessionId': 's1',
              'toolCall': {
                'toolCallId': 'p10', 'title': 'Edit calc.js', 'kind': 'edit', 'rawInput': {'file_path': 'src/calc.js'},
                'content': [
                  {'type': 'diff', 'path': 'src/calc.js', 'oldText': 'export function add(a, b) {\n  return a - b;\n}', 'newText': 'export function add(a, b) {\n  return a + b;\n}'},
                ],
              },
              'options': permissionOptions,
            },
          });
          await _let(tester);
          await tester.pumpWidget(MaterialApp(
            theme: themeFor(id, brightness),
            builder: (context, child) => AppTextHost(language: null, child: child!),
            home: Scaffold(
              body: ListenableBuilder(
                listenable: scene.store,
                builder: (context, _) => Column(children: [if (scene.session.pendingPermissions.isNotEmpty) SessionPermissionCard(store: scene.store, session: scene.session)]),
              ),
            ),
          ));
          await tester.pump();
          final look = Theme.of(tester.element(find.byKey(const Key('permission-card')))).extension<ChatLook>()!;
          final shape = Theme.of(tester.element(find.byKey(const Key('permission-card')))).cardTheme.shape! as RoundedRectangleBorder;
          expect(shape.side.color, look.border, reason: 'the edge is the look\'s border colour');
          expect(tester.widget<Card>(find.byKey(const Key('permission-card'))).shape, isNull, reason: 'and the card does not set its own');

          double chroma(Color c) => [c.r, c.g, c.b].reduce((a, b) => a > b ? a : b) - [c.r, c.g, c.b].reduce((a, b) => a < b ? a : b);
          if (brightness == Brightness.light) {
            expect(chroma(look.added), greaterThanOrEqualTo(chroma(look.removed) - 0.02), reason: 'added lines are as clearly green as removed ones are red');
            expect(look.added.g, greaterThan(look.added.r));
            expect(look.removed.r, greaterThan(look.removed.g));
          }

          // The plain text of a changed line, against that line's own background. The syntax colours of the look (a keyword's accent, a
          // string's green) are the look's, and are not held to this.
          final diff = find.byType(DiffView);
          var lines = 0;
          for (final background in [look.added, look.removed]) {
            final rows = find.descendant(of: diff, matching: find.byWidgetPredicate((w) => w is Container && w.color == background));
            for (final row in rows.evaluate()) {
              lines++;
              for (final rich in find.descendant(of: find.byWidget(row.widget), matching: find.byType(RichText)).evaluate().map((e) => e.widget as RichText)) {
                final defaults = DefaultTextStyle.of(row).style;
                rich.text.visitChildren((span) {
                  if (span is TextSpan && (span.text ?? '').trim().isNotEmpty) {
                    final color = span.style?.color ?? rich.text.style?.color ?? defaults.color ?? look.text;
                    if (color == look.accent || color == look.success || color == look.warning || color == look.muted) return true;
                    final lighter = color.computeLuminance() > background.computeLuminance() ? color : background;
                    final darker = identical(lighter, color) ? background : color;
                    final ratio = (lighter.computeLuminance() + 0.05) / (darker.computeLuminance() + 0.05);
                    expect(ratio, greaterThanOrEqualTo(4.5), reason: '"${span.text}" ${color.toARGB32().toRadixString(16)} on ${background.toARGB32().toRadixString(16)}');
                  }
                  return true;
                });
              }
            }
          }
          expect(lines, greaterThanOrEqualTo(2), reason: 'a changed line of each kind was looked at');
        });
      }
    }
  });

  test('the words exist in English and Spanish, with the same placeholders', () {
    final keys = AppText.english;
    expect(keys('permission.deny_and_stop'), 'Deny and stop');
    final spanish = AppText(language: 'es');
    expect(spanish('permission.deny_and_stop'), 'Denegar y detener');
    expect(spanish('permission.lasting'), 'Permitir siempre aquí');
    expect(spanish('permission.more_choices'), 'Más opciones');
    expect(permissionWords(spanish).question('Claude', 'Edit calc.js'), '¿Permitir que Claude haga esto: Edit calc.js?');
    expect(permissionWords(spanish).refused('Claude'), 'Claude no recibió la respuesta. Inténtalo de nuevo.');
    expect(permissionWords(keys).question('Claude', 'Edit calc.js'), 'Allow Claude to edit calc.js?');
    expect(File('lib/l10n/base_text.dart').existsSync(), isTrue);
  });
}
