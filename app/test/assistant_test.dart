// The assistant's panel: the host's two methods read, the rail's button and the shortcut that open it, its conversation drawn from
// the store as any shared session is, a composer with the source and model pills and nothing else, and the ways out of the panel
// (hide, widen into the centre, pop out into a window).
import 'dart:io' show Directory;

import 'package:canoa/assistant/assistant.dart';
import 'package:canoa/assistant/assistant_panel.dart';
import 'package:canoa/chat/palette.dart';
import 'package:canoa/desktop/control_client.dart' show ControlFailed;
import 'package:canoa/l10n/app_text.dart';
import 'package:canoa/popout/popout_hub.dart';
import 'package:canoa/session_store.dart';
import 'package:canoa/shell/app_palette.dart' show ConversationHandle;
import 'package:canoa/shell/canoa_layout.dart';
import 'package:canoa/theme/look.dart';
import 'package:flutter/foundation.dart' show TargetPlatform, debugDefaultTargetPlatformOverride;
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';

import 'fixtures/app_fixture.dart';
import 'fixtures/options_agent.dart';
import 'fixtures/popout_windows.dart';
import 'fixtures/store_fixtures.dart' show PlatformTolerant;
import 'fixtures/store_link.dart';

/// A host that answers the assistant's two methods, and records what it was asked.
final class _Host {
  _Host({this.source = 'Scripted'});

  String? source;
  String preset = 'assistant';
  final asked = <String>[];
  Object? openFails;

  Future<Object?> call(String method, Map<String, Object?> params) async {
    asked.add(method);
    switch (method) {
      case 'assistant/info':
        return {'configured': source != null, 'source': source, 'preset': source == null ? null : preset};
      case 'assistant/open':
        if (openFails case final failure?) throw failure;
        if (source == null) throw const ControlFailed(-32002, 'this host has no assistant');
        return {'session_id': 'o1', 'created': asked.where((each) => each == 'assistant/open').length == 1, 'source': source, 'cwd': '/assistant', 'preset': preset};
    }
    throw ControlFailed(-32601, 'no such method $method');
  }
}

/// A session of the store on a stand-in agent that offers a mode, a model and an effort, attached as a shared session is.
Future<ChatSession> _session(WidgetTester tester, SessionStore store, OptionsAgent agent, {String title = 'Assistant'}) async {
  final session = await tester.runAsync(() async {
    final client = await agent.start(scripted);
    await client.openSession(cwd: '/work');
    final made = store.addProviderSession(title: title, agent: 'Scripted', peerId: client.peerId, remoteSessionId: 'o1');
    store.attachVerifiedClient(made.id, client, record: false);
    return made;
  });
  agent
    ..model = 'opus'
    ..agentSets('ask');
  await settle(tester);
  return session!;
}

Widget _around(Widget child) => MaterialApp(
  theme: canoaLook.theme(Brightness.light),
  home: AppTextHost(language: 'en', child: Scaffold(body: child)),
);

void main() {
  setUpAll(() => goldenFileComparator = PlatformTolerant(Uri.file('${Directory.current.path}/test/assistant_test.dart')));

  group('the controller', () {
    AssistantController make(_Host host, {List<AssistantOpened>? attached, List<ChatSession>? widened, bool Function(ChatSession)? isOpen}) {
      final store = SessionStore();
      final session = store.createDraft(title: 'Assistant');
      return AssistantController(
        host.call,
        attach: (opened) async {
          attached?.add(opened);
          return session;
        },
        widen: (shown) => widened?.add(shown),
        isOpen: isOpen ?? (_) => true,
      );
    }

    test('a host with no assistant says so, and opening does nothing', () async {
      final host = _Host(source: null);
      final controller = make(host);
      await controller.refresh();
      expect(controller.configured, isFalse);
      await controller.show();
      expect(controller.shown, isFalse);
      expect(host.asked, ['assistant/info'], reason: 'assistant/open is never asked of a host that has none');
    });

    test('a host that does not know the method has none', () async {
      final controller = AssistantController((method, params) async => throw const ControlFailed(-32601, 'no such method'), attach: (_) async => throw StateError('no'), widen: (_) {});
      await controller.refresh();
      expect(controller.configured, isFalse);
    });

    test('info reads whether it is configured, with its source and preset', () async {
      final controller = make(_Host());
      await controller.refresh();
      expect(controller.configured, isTrue);
      expect((controller.info.source, controller.info.preset), ('Scripted', 'assistant'));
    });

    test('opening asks the host for the session and attaches to what it names, once', () async {
      final host = _Host();
      final attached = <AssistantOpened>[];
      final controller = make(host, attached: attached);
      await controller.refresh();
      await controller.show();
      expect(controller.shown, isTrue);
      expect(host.asked, ['assistant/info', 'assistant/open']);
      expect(attached.map((each) => (each.sessionId, each.source, each.preset, each.created, each.cwd)), [('o1', 'Scripted', 'assistant', true, '/assistant')]);
      expect(controller.session, isNotNull);

      await controller.toggle();
      expect(controller.shown, isFalse);
      await controller.toggle();
      expect(controller.shown, isTrue);
      expect(host.asked.where((each) => each == 'assistant/open'), hasLength(1), reason: 'the session is held, so nothing is asked again');
    });

    test('a session the store no longer holds is opened again', () async {
      final host = _Host();
      var held = true;
      final controller = make(host, isOpen: (_) => held);
      await controller.refresh();
      await controller.show();
      controller.hide();
      held = false;
      await controller.show();
      expect(host.asked.where((each) => each == 'assistant/open'), hasLength(2));
    });

    test('a refusal is kept in the host\'s words and Try again asks once more', () async {
      final host = _Host()..openFails = const ControlFailed(-32002, 'the assistant\'s source is not running');
      final controller = make(host);
      await controller.refresh();
      await controller.show();
      expect(controller.session, isNull);
      expect(controller.problem, contains('the assistant\'s source is not running'));
      host.openFails = null;
      await controller.retry();
      expect(controller.problem, isNull);
      expect(controller.session, isNotNull);
    });

    test('widening hides the panel and hands the conversation over', () async {
      final widened = <ChatSession>[];
      final controller = make(_Host(), widened: widened);
      await controller.refresh();
      await controller.show();
      controller.widenNow();
      expect(controller.shown, isFalse);
      expect(widened, [controller.session]);
    });

    test('a host that stops having one hides the panel', () async {
      final host = _Host();
      final controller = make(host);
      await controller.refresh();
      await controller.show();
      host.source = null;
      await controller.refresh();
      expect(controller.configured, isFalse);
      expect(controller.shown, isFalse);
    });
  });

  group('the shortcut', () {
    test('Ctrl+Alt+I is in the table, and may be rebound like the others', () {
      final table = shortcutTable();
      final activator = table.activator('assistant')!;
      expect((activator.trigger, activator.control, activator.alt, activator.meta), (LogicalKeyboardKey.keyI, true, true, false));
      expect(table.keys('assistant'), 'Ctrl+Alt+I');
      final moved = shortcutTable({'assistant': 'Ctrl+Shift+J'});
      final activatorMoved = moved.activator('assistant')!;
      expect((activatorMoved.trigger, activatorMoved.shift, activatorMoved.alt), (LogicalKeyboardKey.keyJ, true, false));
      expect(moved.keys('assistant'), 'Ctrl+Shift+J');
    });

    test('on a Mac it is Control+Command+I, which leaves Option+I to typing', () {
      debugDefaultTargetPlatformOverride = TargetPlatform.macOS;
      addTearDown(() => debugDefaultTargetPlatformOverride = null);
      final activator = shortcutTable().activator('assistant')!;
      expect((activator.control, activator.meta, activator.alt), (true, true, false));
      expect(assistantKeys, '⌃⌘I');
    });
  });

  group('the panel', () {
    // The hub each panel of a test was given, to ask it afterwards.
    final hubs = Expando<PopoutHub>();

    Future<(AssistantController, SessionStore, OptionsAgent, ChatSession)> panel(
      WidgetTester tester, {
      List<ChatSession>? widened,
      FakeWindows? windows,
      Size size = const Size(1280, 800),
    }) async {
      await tester.binding.setSurfaceSize(size);
      addTearDown(() => tester.binding.setSurfaceSize(null));
      final store = SessionStore();
      final agent = OptionsAgent();
      final session = await _session(tester, store, agent);
      final controller = AssistantController(_Host().call, attach: (_) async => session, widen: (shown) => widened?.add(shown), isOpen: (_) => true);
      addTearDown(controller.dispose);
      final hub = windows == null ? null : PopoutHub(store, windows);
      if (hub != null) addTearDown(hub.dispose);
      hubs[controller] = hub;
      final handle = ConversationHandle()..popout = hub;
      await tester.pumpWidget(_around(AssistantPanel(controller: controller, store: store, layout: CanoaLayout(), handle: handle)));
      await tester.runAsync(() async {
        await controller.refresh();
        await controller.show();
      });
      await frames(tester);
      return (controller, store, agent, session);
    }

    testWidgets('the panel draws nothing until it is opened', (tester) async {
      await tester.pumpWidget(_around(AssistantPanel(
        controller: AssistantController(_Host().call, attach: (_) async => throw StateError('no'), widen: (_) {}),
        store: SessionStore(),
        layout: CanoaLayout(),
        handle: ConversationHandle(),
      )));
      expect(find.byKey(const Key('assistant-panel')), findsNothing);
    });

    testWidgets('its composer has the source and model pills, set from the preset, and nothing else to choose', (tester) async {
      await panel(tester);
      expect(find.byKey(const Key('assistant-panel')), findsOneWidget);
      expect(find.text('Assistant'), findsOneWidget);
      expect(find.descendant(of: find.byKey(const Key('assistant-source')), matching: find.text('Scripted')), findsOneWidget);
      expect(find.descendant(of: find.byKey(const Key('option-model')), matching: find.text('Opus')), findsOneWidget, reason: 'the model, with no effort beside it');
      for (final absent in const ['option-effort', 'option-mode', 'new-session-source', 'new-session-folder', 'new-session-place']) {
        expect(find.byKey(Key(absent)), findsNothing, reason: absent);
      }
      expect(find.text('Opus · Low'), findsNothing);
      // What is set by the preset is not chosen from the composer.
      await tester.tap(find.byKey(const Key('option-model')));
      await frames(tester);
      expect(find.byKey(const Key('session-picker')), findsNothing);
      await tester.tap(find.byKey(const Key('assistant-source')));
      await frames(tester);
      expect(find.byKey(const Key('session-picker')), findsNothing);
    });

    testWidgets('a message written in it goes to the assistant, not to the conversation selected in the list', (tester) async {
      final (_, store, agent, session) = await panel(tester);
      final other = OptionsAgent();
      final elsewhere = await _session(tester, store, other, title: 'Elsewhere');
      store.select(elsewhere.id);
      await frames(tester);
      expect(store.selected, isNot(same(session)));

      await send(tester, 'What is on today?');
      await until(tester, () => agent.methods.contains('session/prompt'), 'the assistant\'s prompt');
      expect(other.methods, isNot(contains('session/prompt')));
      expect(store.selected, same(elsewhere), reason: 'the list stays where it was');
    });

    testWidgets('Stop ends the assistant\'s own turn', (tester) async {
      final (_, store, agent, _) = await panel(tester);
      agent.holdTurns = true;
      final other = OptionsAgent();
      store.select((await _session(tester, store, other, title: 'Elsewhere')).id);
      await send(tester, 'Take your time');
      await until(tester, () => find.byKey(const Key('composer-stop')).evaluate().isNotEmpty, 'the Stop button');
      await tester.tap(find.byKey(const Key('composer-stop')));
      await settle(tester);
      expect(agent.methods, contains('session/cancel'));
      expect(other.methods, isNot(contains('session/cancel')));
      agent.finishTurn();
      await settle(tester);
    });

    testWidgets('Hide closes the panel and the conversation goes on in the store', (tester) async {
      final (controller, store, _, session) = await panel(tester);
      await tester.tap(find.byKey(const Key('assistant-hide')));
      await frames(tester);
      expect(controller.shown, isFalse);
      expect(find.byKey(const Key('assistant-panel')), findsNothing);
      expect(store.sessions, contains(session));
    });

    testWidgets('widening moves the conversation into the centre and takes the panel away', (tester) async {
      final widened = <ChatSession>[];
      final (controller, _, _, session) = await panel(tester, widened: widened);
      await tester.tap(find.byTooltip('More'));
      await frames(tester);
      await tester.tap(find.text('Open in the main view'));
      await frames(tester);
      expect(widened, [session]);
      expect(controller.shown, isFalse);
    });

    testWidgets('popping out opens a window of its own for it, as any conversation does, and takes the panel away', (tester) async {
      final windows = FakeWindows();
      final (controller, _, _, session) = await panel(tester, windows: windows);
      final hub = hubs[controller]!;
      await tester.tap(find.byTooltip('More'));
      await frames(tester);
      await tester.tap(find.text('Open in new window'));
      await settle(tester);
      expect(windows.opened, hasLength(1));
      expect(hub.isPoppedOut(session), isTrue);
      expect(controller.shown, isFalse);
    });

    testWidgets('the header\'s memories button shows the memories in place of the conversation, and back returns', (tester) async {
      final (controller, _, _, _) = await panel(tester);
      await tester.tap(find.byTooltip('More'));
      await frames(tester);
      await tester.tap(find.text('Memories'));
      await settle(tester);
      expect(find.byKey(const Key('memories-view')), findsOneWidget);
      // This stand-in host has no memory service: its refusal is shown in its words, which asked the host for the list.
      expect(find.byKey(const Key('memories-error')), findsOneWidget);
      expect(controller.shown, isTrue);
      await tester.tap(find.byKey(const Key('memories-back')));
      await settle(tester);
      expect(find.byKey(const Key('memories-view')), findsNothing);
      expect(find.byKey(const Key('assistant-memories')), findsNothing);
    });

    testWidgets('a host that refuses says why, and Try again asks again', (tester) async {
      await tester.binding.setSurfaceSize(const Size(1280, 800));
      addTearDown(() => tester.binding.setSurfaceSize(null));
      final host = _Host()..openFails = const ControlFailed(-32002, 'the assistant\'s source is not running');
      final controller = AssistantController(host.call, attach: (_) async => throw StateError('not reached'), widen: (_) {});
      addTearDown(controller.dispose);
      await tester.pumpWidget(_around(AssistantPanel(controller: controller, store: SessionStore(), layout: CanoaLayout(), handle: ConversationHandle())));
      await tester.runAsync(() async {
        await controller.refresh();
        await controller.show();
      });
      await frames(tester);
      expect(find.byKey(const Key('assistant-problem')), findsOneWidget);
      expect(find.textContaining('the assistant\'s source is not running'), findsOneWidget);
      host.openFails = null;
      await tester.tap(find.byKey(const Key('assistant-retry')));
      await settle(tester);
      // The stand-in attach then fails in its own words, which shows the panel asked again.
      expect(host.asked.where((each) => each == 'assistant/open'), hasLength(2));
      expect(find.textContaining('not reached'), findsOneWidget);
    });
    for (final (name, size) in const [('desktop', Size(1280, 800)), ('phone', Size(390, 844))]) {
      testWidgets('golden: the panel at $name width, a conversation and the source and model pills under the box', (tester) async {
        await panel(tester, size: size);
        await send(tester, 'What is on today?');
        await until(tester, () => find.text('Done.', findRichText: true).evaluate().isNotEmpty, 'the answer');
        await expectLater(find.byType(MaterialApp), matchesGoldenFile('goldens/assistant_panel_$name.png'));
      });
    }
  });

  group('in the app', () {
    Future<FakeStoreHost> app(WidgetTester tester, {String? source}) async {
      final host = FakeStoreHost(const [])..assistantSource = source;
      await pumpApp(
        tester,
        SessionStore()..createDraft(title: 'Work'),
        linked: (name) => name == '@control' ? host.open() : throw StateError('nothing starts in this test: $name'),
      );
      await settle(tester);
      return host;
    }

    Future<void> press(WidgetTester tester) async {
      await tester.sendKeyDownEvent(LogicalKeyboardKey.controlLeft);
      await tester.sendKeyDownEvent(LogicalKeyboardKey.altLeft);
      await tester.sendKeyEvent(LogicalKeyboardKey.keyI);
      await tester.sendKeyUpEvent(LogicalKeyboardKey.altLeft);
      await tester.sendKeyUpEvent(LogicalKeyboardKey.controlLeft);
      await settle(tester);
    }

    testWidgets('a host with no assistant has no button, and the shortcut does nothing', (tester) async {
      final host = await app(tester);
      expect(host.params['assistant/info'], isNotEmpty, reason: 'the app asked');
      expect(find.byKey(const Key('assistant-button')), findsNothing);
      await press(tester);
      expect(find.byKey(const Key('assistant-panel')), findsNothing);
      expect(host.calls, isNot(contains('assistant/open')));
    });

    testWidgets('a host with one gets a button in the rail, which opens the panel and asks the host for the session', (tester) async {
      final host = await app(tester, source: 'Scripted');
      expect(find.byKey(const Key('assistant-button')), findsOneWidget);
      expect(find.byTooltip('Assistant (Ctrl+Alt+I)'), findsOneWidget);
      await tester.tap(find.byKey(const Key('assistant-button')));
      await settle(tester);
      expect(host.calls.where((each) => each == 'assistant/open'), hasLength(1));
      expect(find.byKey(const Key('assistant-panel')), findsOneWidget);
      // This stand-in host starts no agent, so the attach is refused and the panel says so; the attach itself is in `shared_session_test`.
      expect(find.byKey(const Key('assistant-problem')), findsOneWidget);
      await tester.tap(find.byKey(const Key('assistant-button')));
      await settle(tester);
      expect(find.byKey(const Key('assistant-panel')), findsNothing);
      await finish(tester);
    });

    testWidgets('Ctrl+Alt+I opens the panel, and again hides it', (tester) async {
      final host = await app(tester, source: 'Scripted');
      await press(tester);
      expect(host.calls, contains('assistant/open'));
      expect(find.byKey(const Key('assistant-panel')), findsOneWidget);
      await press(tester);
      expect(find.byKey(const Key('assistant-panel')), findsNothing);
      await finish(tester);
    });

    testWidgets('the shortcut is in the help sheet', (tester) async {
      await app(tester, source: 'Scripted');
      expect(shortcutTable().help.map((line) => line.what), contains('Open the assistant, or hide it'));
    });
  });
}
