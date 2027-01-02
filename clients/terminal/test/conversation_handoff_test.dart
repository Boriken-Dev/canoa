import 'package:canoa_client/ledger/host_conversation.dart';
import 'package:canoa_terminal/chat.dart';
import 'package:canoa_terminal/conversation_handoff.dart';
import 'package:caney_core/chords.dart';
import 'package:caney_tui/caney_tui.dart';
import 'package:coqui_acp/coqui_acp.dart';
import 'package:coqui_acp_chat/coqui_acp_chat.dart';
import 'package:test/test.dart';

const _enter = Stroke.chord(Chord('Enter'));

void main() {
  const target = HostConversation('echo/agent', 'session + id');
  final web = target.at(
    'https://person:password@localhost:8080/?token=secret#key',
  )!;
  final phone = target.at('https://phone.test/chat/?apiKey=secret')!;

  for (final plain in [false, true]) {
    test(
      '/open lists both destinations and starts only the choice, plain=$plain',
      () async {
        final session = ChatSession(id: 'local');
        addTearDown(session.dispose);
        final started = <Object>[];
        final view = Conversation(session)
          ..plain = plain
          ..size = (columns: 140, rows: 24)
          ..handoff = () async => ConversationHandoff(
            desktopProblem: null,
            web: web,
            phone: [phone],
            startDesktop: () async => started.add(target.key),
            startBrowser: (url) async => started.add(url),
          );

        await _open(view);
        final printed = _draw(view);
        expect(printed, contains('Desktop app'));
        expect(printed, contains('Web page'));
        expect(printed, contains('$web'));
        expect(printed, contains('$phone'));
        if (plain) {
          expect(printed, contains('1  Desktop app'));
          expect(printed, contains('2  Web page'));
        }
        expect(started, isEmpty);

        await _choose(view, '2');
        expect(started, [web]);
        await _open(view);
        await _choose(view, '1');
        expect(started, [web, target.key]);
        expect(view.session, same(session));
      },
    );
  }

  test('unavailable choices explain why and start nothing', () async {
    final session = ChatSession(id: 'local');
    addTearDown(session.dispose);
    final view = Conversation(session)
      ..plain = true
      ..handoff = () async => ConversationHandoff(
        desktopProblem: tr('open_no_desktop'),
        web: null,
        startDesktop: () async => fail('The desktop must not start'),
        startBrowser: (_) async => fail('The browser must not start'),
      );
    await _open(view);
    final rows = _draw(view);
    expect(rows, contains('1  Desktop app'));
    expect(rows, contains(tr('open_no_desktop')));
    expect(rows, contains('2  Web page'));
    expect(rows, contains(tr('open_no_web')));
    await _choose(view, '1');
    await _open(view);
    await _choose(view, '2');
  });

  test(
    'the picker leaves a pending permission and an unsent draft in place',
    () async {
      final session = ChatSession(id: 'local');
      addTearDown(session.dispose);
      final view = Conversation(session)
        ..handoff = () async => ConversationHandoff(
          desktopProblem: null,
          web: web,
          startDesktop: () async {},
          startBrowser: (_) async {},
        );
      view.input.before = 'unsent draft';
      session.apply(
        AcpSessionUpdate('local', {
          'sessionUpdate': 'state_update',
          'state': 'running',
        }),
      );
      session.askPermission(
        AcpPermissionRequest(
          sessionId: 'local',
          toolCallId: 'edit',
          options: const [
            AcpPermissionOption(
              optionId: 'allow',
              name: 'Allow',
              kind: 'allow_once',
            ),
          ],
        ),
      );
      await Future<void>.delayed(Duration.zero);
      _draw(view);
      expect(session.pendingPermissions, hasLength(1));
      await _open(view);
      expect(_draw(view), contains(tr('cmd_open')));
      await _choose(view, '1');
      expect(session.pendingPermissions, hasLength(1));
      session.withdraw(session.pendingPermissions.single, Withdrawal.elsewhere);
      expect(_draw(view), contains('unsent draft'));
    },
  );

  test(
    'addresses carry only the encoded session and use the ask notifier page',
    () {
      expect(web.userInfo, isEmpty);
      expect(web.fragment, isEmpty);
      expect(web.queryParameters, {'conversation': target.key});
      final parsed = HostConversation.parse(
        web.queryParameters['conversation']!,
      )!;
      expect((parsed.entry, parsed.session), (target.entry, target.session));
      final pages = ConversationHandoff.phonePages({
        'value': {
          'ask': ['phone'],
          'notifiers': {
            'phone': {
              'provider': 'ntfy',
              'settings': {'page': 'https://phone.test/chat/?apiKey=secret'},
            },
            'spare': {
              'provider': 'ntfy',
              'settings': {'page': 'https://other.test/'},
            },
          },
        },
      }, target);
      expect(pages, {phone});
      expect(phone.queryParameters, {'conversation': target.key});
      expect(phone.path, '/chat/');
      expect(target.at('file:///tmp/canoa'), isNull);
    },
  );
}

Future<void> _open(Conversation view) async {
  await view.press(const Stroke.typed('/open'));
  await view.press(_enter);
}

Future<void> _choose(Conversation view, String number) async {
  if (view.plain) {
    await view.press(Stroke.typed(number));
  } else if (number == '2') {
    await view.press(const Stroke.chord(Chord('Down')));
  }
  await view.press(_enter);
}

String _draw(Conversation view) {
  late String printed;
  view.render((fixed, live) {
    printed = [
      ...fixed,
      ...live,
    ].map((line) => line.map((span) => span.text).join()).join('\n');
  });
  return printed;
}
