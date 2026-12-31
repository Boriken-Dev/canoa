// Settings > Notifications, drawn from what the host lists: each event with the notifiers it goes to, the notifiers with their state, and
// the forms that add, test and remove one. Every word comes from the app's text, in English and in Spanish.
import 'dart:async';
import 'dart:convert';

import 'package:canoa/attention/notifications_host.dart';
import 'package:canoa/desktop/control_client.dart';
import 'package:canoa/desktop/host_control.dart';
import 'package:canoa/desktop/host_tool.dart';
import 'package:canoa/forms/form_types.dart';
import 'package:canoa/l10n/app_text.dart';
import 'package:canoa/settings/notifications_section.dart';
import 'package:caney/shell.dart' show NoticeView, ShellNotices, ShellNoticesScope;
import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';

import 'fixtures/dialog_checks.dart';
import 'fixtures/settings_fixture.dart';
import 'fixtures/guatiao_fixture.dart';
import 'fixtures/removal.dart';

const _events = ['permission', 'question', 'ask', 'finished', 'failed', 'usage_warn', 'usage_stop', 'update_failed', 'host_restarted', 'host_updated', 'setup_changed'];

final class _Link implements HostLink {
  final inbox = StreamController<String>();
  final calls = <({String method, Map<String, Object?> params})>[];

  @override
  Stream<String> get messages => inbox.stream;

  @override
  Future<void> send(String message) async {
    final request = jsonDecode(message) as Map<String, dynamic>;
    if (request['method'] == null) return;
    calls.add((method: '${request['method']}', params: (request['params'] as Map).cast<String, Object?>()));
    inbox.add(jsonEncode({'jsonrpc': '2.0', 'id': request['id'], 'result': <String, Object?>{}}));
  }

  @override
  Future<void> close() async => inbox.close();
}

final class _Host implements NotificationsHost {
  _Host() {
    for (final id in _events) {
      routes[id] = id.startsWith('host_') ? [] : ['desktop'];
    }
  }

  final routes = <String, List<String>>{};
  final entries = <String, Map<String, Object?>>{};
  final saved = <({String name, String provider, Map<String, Object?> settings, Map<String, Object?> secrets})>[];
  final removed = <({String name, Map<String, List<String>> routes})>[];
  final tested = <String>[];
  bool testOk = true;

  static const providers = [
    NotifierProvider(
      id: 'ntfy',
      title: 'Phone push',
      help: 'A notice through a ntfy server.',
      schema: {
        'type': 'object',
        'required': ['topic'],
        'properties': {
          'topic': {'type': 'string', 'title': 'Topic'},
          'token': {'type': 'string', 'title': 'Token', 'writeOnly': true},
          'redact': {'type': 'boolean', 'title': 'Redact', 'default': false},
        },
      },
      form: {},
    ),
    NotifierProvider(
      id: 'mail',
      title: 'Mail as the provider names it',
      help: 'Sends by mail.',
      schema: {
        'type': 'object',
        'required': ['account', 'to'],
        'properties': {
          'account': {'type': 'string', 'title': 'Mail account as the schema names it'},
          'to': {'type': 'array', 'title': 'Send to as the schema names it', 'items': {'type': 'string'}},
        },
      },
      form: {},
    ),
  ];

  @override
  Future<NotificationsSnapshot> list() async => NotificationsSnapshot(
    events: [
      for (final id in _events) NotificationEvent(id: id, title: 'host $id', notifiers: [...routes[id]!], set: false),
    ],
    notifiers: [
      const NotifierRow(name: 'desktop', provider: 'desktop', title: 'Desktop', state: 'no window is open'),
      for (final MapEntry(:key, :value) in entries.entries)
        NotifierRow(
          name: key,
          provider: value['provider'] as String? ?? 'ntfy',
          title: value['provider'] == 'mail' ? 'Mail' : 'Phone push',
          state: value['again'] == null ? 'ready' : 'Enter token again because topic changed.',
          enterAgain: value['again'] as FieldRefusal?,
          schema: providers.first.schema,
          origin: value['layer'] as String?,
          removable: value['layer'] == null,
          settings: (value['settings'] as Map?)?.cast<String, Object?>() ?? const {},
        ),
    ],
    providers: providers,
  );

  @override
  Future<void> route(String event, List<String> names) async => routes[event] = names;

  @override
  Future<void> save(String name, String provider, Map<String, Object?> settings, Map<String, Object?> secrets) async {
    saved.add((name: name, provider: provider, settings: settings, secrets: secrets));
    entries[name] = {
      'provider': provider,
      'settings': {
        ...settings,
        for (final MapEntry(:key, :value) in secrets.entries)
          key: value == secretPlaceholder ? secretPlaceholder : secretPlaceholder,
      },
    };
  }

  @override
  Future<void> remove(String name, Map<String, List<String>> changed) async {
    removed.add((name: name, routes: changed));
    entries.remove(name);
    routes.addAll(changed);
  }

  @override
  Future<NotifierTest> test(String name) async {
    tested.add(name);
    return NotifierTest(ok: testOk, why: testOk ? null : 'the server said no');
  }
}

Future<(_Host, NotificationsController)> _open(WidgetTester tester, {_Host? host}) async {
  final held = host ?? _Host();
  final controller = NotificationsController(host: held);
  addTearDown(controller.dispose);
  await openSettings(tester, section: 'notifications', notifications: controller);
  await tester.pumpAndSettle();
  return (held, controller);
}

void main() {
  testWidgets('a notifier whose token is to be entered again says so in the words of the app', (tester) async {
    final host = _Host()..entries['phone'] = {'provider': 'ntfy', 'again': const FieldRefusal('token', 'topic')};
    await _open(tester, host: host);
    expect(find.textContaining('Token: Enter this secret again because Topic changed.'), findsOneWidget);
  });

  test('a row reads the secret to enter again as data', () {
    final row = NotifierRow.parse({
      'name': 'phone',
      'provider': 'ntfy',
      'state': 'x',
      'enter_again': {'member': 'token', 'setting': 'topic'},
    });
    expect((row!.enterAgain!.member, row.enterAgain!.setting), ('token', 'topic'));
  });

  testWidgets('every event of the host is a row with its notifiers as chips, and an event that goes nowhere says Off', (tester) async {
    await _open(tester);
    expect(find.text('A session asks leave to use a tool'), findsOneWidget);
    expect(find.text('The host restarted'), findsOneWidget);
    expect(find.byKey(const Key('notification-off host_restarted')), findsOneWidget);
    expect(find.byKey(const Key('notification-off permission')), findsNothing);
    final chip = tester.widget<FilterChip>(find.byKey(const Key('notification-route permission desktop')));
    expect(chip.selected, isTrue);
    expect(tester.widget<FilterChip>(find.byKey(const Key('notification-route host_restarted desktop'))).selected, isFalse);
  });

  testWidgets('choosing a chip writes the event\'s list through the host and the row follows', (tester) async {
    final (host, _) = await _open(tester);
    await tester.tap(find.byKey(const Key('notification-route finished desktop')));
    await tester.pumpAndSettle();
    expect(host.routes['finished'], isEmpty);
    expect(find.byKey(const Key('notification-off finished')), findsOneWidget);
    await tester.tap(find.byKey(const Key('notification-route host_updated desktop')));
    await tester.pumpAndSettle();
    expect(host.routes['host_updated'], ['desktop']);
  });

  testWidgets('desktop is listed with its state, can be tested, and cannot be removed', (tester) async {
    final (host, _) = await _open(tester);
    expect(find.byKey(const Key('notifier desktop')), findsOneWidget);
    expect(find.textContaining('no window is open'), findsOneWidget);
    expect(find.byKey(const Key('notifier-remove desktop')), findsNothing);
    await tester.tap(find.byKey(const Key('notifier-test desktop')));
    await tester.pumpAndSettle();
    expect(host.tested, ['desktop']);
    expect(find.text('The test notice was sent.'), findsWidgets);
    host.testOk = false;
    await tester.tap(find.byKey(const Key('notifier-test desktop')));
    await tester.pumpAndSettle();
    expect(find.text('Not sent: the server said no'), findsWidgets);
  });

  testForm('a notifier is added from the kind the host offers; its secret goes apart from the settings', (tester) async {
    final (host, _) = await _open(tester);
    await tester.tap(find.byKey(const Key('add-notifier')));
    await tester.pumpAndSettle();
    await tester.tap(find.byKey(const Key('add-notifier-submit')));
    await tester.pumpAndSettle();
    expect(find.text('Name the notifier'), findsOneWidget);
    await tester.enterText(find.byKey(const Key('notifier-name')), 'Bad Name');
    await tester.tap(find.byKey(const Key('add-notifier-submit')));
    await tester.pumpAndSettle();
    expect(find.text('A name is 1 to 32 lower-case letters, digits, - and _'), findsOneWidget);
    await tester.enterText(find.byKey(const Key('notifier-name')), 'phone');
    await tester.enterText(find.byKey(const Key('form-field-topic')), 'mine');
    await tester.enterText(find.byKey(const Key('form-field-token')), 's3cret');
    await tester.tap(find.byKey(const Key('add-notifier-submit')));
    await tester.pumpAndSettle();
    final saved = host.saved.single;
    expect(saved.name, 'phone');
    expect(saved.provider, 'ntfy');
    expect(saved.settings, {'topic': 'mine'});
    expect(saved.secrets, {'token': 's3cret'});
    expect(find.byKey(const Key('notifier phone')), findsOneWidget);
    expect(find.byKey(const Key('add-notifier-dialog')), findsNothing);
  });

  testForm('a notifier the app has words for is offered by them, its form too, and the mail one saves its account and addresses', (tester) async {
    final (host, _) = await _open(tester);
    await tester.tap(find.byKey(const Key('add-notifier')));
    await tester.pumpAndSettle();
    await tester.tap(find.byKey(const Key('notifier-kind-picker')));
    await tester.pumpAndSettle();
    expect(find.text('Mail as the provider names it'), findsNothing);
    await tester.tap(find.text('Mail').last);
    await tester.pumpAndSettle();
    expect(find.textContaining('Sends each notice by mail from one of your mail accounts'), findsOneWidget);
    expect(find.text('Mail account (required)'), findsOneWidget);
    expect(find.text('Send to (required)'), findsOneWidget);
    expect(find.textContaining('as the schema names it'), findsNothing);
    await tester.enterText(find.byKey(const Key('notifier-name')), 'inbox');
    await tester.enterText(find.byKey(const Key('form-field-account')), 'work');
    await tester.enterText(find.byKey(const Key('form-field-to')), 'me@example.test\nphone@carrier.example');
    await tester.tap(find.byKey(const Key('add-notifier-submit')));
    await tester.pumpAndSettle();
    final saved = host.saved.single;
    expect(saved.provider, 'mail');
    expect(saved.settings, {
      'account': 'work',
      'to': ['me@example.test', 'phone@carrier.example'],
    });
  });

  testWidgets('a notifier is removed after asking, and with it the name goes out of every list that held it', (tester) async {
    final host = _Host()
      ..entries['phone'] = {}
      ..routes['permission'] = ['desktop', 'phone']
      ..routes['failed'] = ['phone'];
    await _open(tester, host: host);
    await tester.tap(find.byKey(const Key('notifier-remove phone')));
    await tester.pumpAndSettle();
    expect(find.text('Remove "phone"?'), findsOneWidget);
    await agreeToRemove(tester);
    await tester.pumpAndSettle();
    final removed = host.removed.single;
    expect(removed.name, 'phone');
    expect(removed.routes, {'permission': ['desktop'], 'failed': <String>[]});
    expect(find.byKey(const Key('notifier phone')), findsNothing);
  });

  testWidgets('a notifier a lower layer defines says so and has no Remove or Edit', (tester) async {
    final host = _Host()..entries['team'] = {'layer': 'the system\'s canoa.cfg'};
    await _open(tester, host: host);
    expect(find.textContaining('Set in the system\'s canoa.cfg'), findsOneWidget);
    expect(find.byKey(const Key('notifier-edit team')), findsNothing);
    expect(find.byKey(const Key('notifier-remove team')), findsNothing);
  });

  testForm('a removable notifier can be edited with fixed name and untouched secret kept', (tester) async {
    final host = _Host()
      ..entries['phone'] = {
        'provider': 'ntfy',
        'settings': {'topic': 'mine', 'token': secretPlaceholder},
      };
    await _open(tester, host: host);
    expect(find.byKey(const Key('notifier-edit desktop')), findsNothing);
    await tester.tap(find.byKey(const Key('notifier-edit phone')));
    await tester.pumpAndSettle();

    expect(find.byKey(const Key('add-notifier-dialog')), findsOneWidget);
    final nameField = tester.widget<TextField>(find.byKey(const Key('notifier-name')));
    expect(nameField.controller?.text, 'phone');
    expect(nameField.readOnly, isTrue);
    final picker = tester.widget<DropdownButtonFormField<String>>(find.byKey(const Key('notifier-kind-picker')));
    expect(picker.onChanged, isNull);
    expect(tester.widget<TextField>(find.byKey(const Key('form-field-topic'))).controller?.text, 'mine');
    expect(tester.widget<TextField>(find.byKey(const Key('form-field-token'))).controller?.text, '');
    expect(find.byKey(const Key('form-clear-token')), findsOneWidget);

    await tester.enterText(find.byKey(const Key('form-field-topic')), 'alerts');
    await tester.tap(find.byKey(const Key('add-notifier-submit')));
    await tester.pumpAndSettle();
    expect(host.saved.last.name, 'phone');
    expect(host.saved.last.provider, 'ntfy');
    expect(host.saved.last.settings, {'topic': 'alerts'});
    expect(host.saved.last.secrets, {'token': secretPlaceholder});
    expect(find.byKey(const Key('add-notifier-dialog')), findsNothing);

    await tester.tap(find.byKey(const Key('notifier-edit phone')));
    await tester.pumpAndSettle();
    await tester.enterText(find.byKey(const Key('form-field-token')), 'fresh');
    await tester.tap(find.byKey(const Key('add-notifier-submit')));
    await tester.pumpAndSettle();
    expect(host.saved.last.secrets, {'token': 'fresh'});

    await tester.tap(find.byKey(const Key('notifier-edit phone')));
    await tester.pumpAndSettle();
    await tester.tap(find.byKey(const Key('form-clear-token')));
    await tester.pumpAndSettle();
    await tester.tap(find.byKey(const Key('add-notifier-submit')));
    await tester.pumpAndSettle();
    expect(host.saved.last.secrets, isEmpty);
  });

  testForm('ntfy redact is a switch showing its false default', (tester) async {
    final (host, _) = await _open(tester);
    await tester.tap(find.byKey(const Key('add-notifier')));
    await tester.pumpAndSettle();

    final redactSwitch = find.descendant(of: find.byKey(const Key('form-field-redact')), matching: find.byType(Switch));
    expect(redactSwitch, findsOneWidget);
    expect(tester.widget<Switch>(redactSwitch).value, isFalse);

    await tester.enterText(find.byKey(const Key('notifier-name')), 'phone');
    await tester.enterText(find.byKey(const Key('form-field-topic')), 'mine');
    await tester.tap(redactSwitch);
    await tester.pumpAndSettle();
    expect(tester.widget<Switch>(redactSwitch).value, isTrue);
    await tester.tap(find.byKey(const Key('add-notifier-submit')));
    await tester.pumpAndSettle();
    expect(host.saved.last.settings, {'topic': 'mine', 'redact': true});

    await tester.tap(find.byKey(const Key('notifier-edit phone')));
    await tester.pumpAndSettle();
    expect(tester.widget<Switch>(redactSwitch).value, isTrue);
  });

  testWidgets('a page with no host says so, and the Allow button is still there where the device asks', (tester) async {
    await openSettings(tester, section: 'notifications', onAllowNotifications: () async => (allowed: true, why: null));
    expect(find.byKey(const Key('notifications-no-host')), findsOneWidget);
    await tester.tap(find.byKey(const Key('settings-allow-notifications')));
    await tester.pumpAndSettle();
    expect(find.textContaining('shows notifications from'), findsOneWidget);
  });

  group('where macOS asks', () {
    Future<(List<String>, NotificationsController)> mac(WidgetTester tester, NoticeLeave answer, {bool browser = false}) async {
      final asked = <String>[];
      final controller = NotificationsController(host: _Host());
      addTearDown(controller.dispose);
      final notices = ShellNotices();
      addTearDown(notices.dispose);
      await tester.binding.setSurfaceSize(const Size(1000, 1400));
      addTearDown(() => tester.binding.setSurfaceSize(null));
      await tester.pumpWidget(MaterialApp(
        home: ShellNoticesScope(
          notices: notices,
          child: Scaffold(
            body: Stack(children: [
              SingleChildScrollView(
                child: NotificationsSection(
                  controller: controller,
                  browser: browser,
                  onAllowNotifications: () async {
                    asked.add('asked');
                    return answer;
                  },
                ),
              ),
              Align(alignment: Alignment.bottomCenter, child: NoticeView(notices: notices)),
            ]),
          ),
        ),
      ));
      await tester.pumpAndSettle();
      return (asked, controller);
    }

    testWidgets('nothing is asked when the page opens; Allow asks this Mac, and a refusal is said in words with macOS\'s own', (tester) async {
      final (asked, _) = await mac(tester, (allowed: false, why: 'Notifications are off for this app in System Settings.'));
      expect(asked, isEmpty, reason: 'never at the start');
      expect(find.text('This Mac'), findsOneWidget);
      expect(find.text('macOS shows them only once you allow it, and asks you once'), findsOneWidget);
      await tester.ensureVisible(find.byKey(const Key('settings-allow-notifications')));
      await tester.pumpAndSettle();
      await tester.tap(find.byKey(const Key('settings-allow-notifications')));
      await tester.pumpAndSettle();
      expect(asked, ['asked']);
      expect(
        find.text('macOS does not show notifications from Canoa: allow them in System Settings, Notifications. '
            'Notifications are off for this app in System Settings.'),
        findsOneWidget,
      );
    });

    testWidgets('turning this Mac\'s notices on for an event asks in that click, and says nothing more when they are allowed', (tester) async {
      final (asked, controller) = await mac(tester, (allowed: true, why: null));
      await tester.tap(find.byKey(const Key('notification-route host_updated desktop')));
      await tester.pumpAndSettle();
      expect(asked, ['asked']);
      expect(controller.events.firstWhere((event) => event.id == 'host_updated').notifiers, ['desktop']);
      expect(find.textContaining('shows notifications from'), findsNothing);
      await tester.tap(find.byKey(const Key('notification-route finished desktop')));
      await tester.pumpAndSettle();
      expect(asked, ['asked'], reason: 'turning one off asks nothing');
    });

    testWidgets('a browser says it is the browser', (tester) async {
      await mac(tester, (allowed: false, why: null), browser: true);
      expect(find.text('This browser'), findsOneWidget);
      await tester.ensureVisible(find.byKey(const Key('settings-allow-notifications')));
      await tester.pumpAndSettle();
      await tester.tap(find.byKey(const Key('settings-allow-notifications')));
      await tester.pumpAndSettle();
      expect(find.text('This browser did not allow them.'), findsOneWidget);
    });
  });

  test('every word of the page is in Spanish too, and an event the app has no words for is called what the host calls it', () {
    final english = AppText();
    final spanish = AppText(language: 'es');
    for (final id in _events) {
      final key = 'notifications.event.$id';
      expect(english.maybe(key), isNotNull, reason: key);
      expect(spanish(key), isNot(english(key)), reason: '$key is translated');
    }
    for (final key in ['notifications.intro', 'notifications.off', 'notifications.add', 'notifications.test', 'notifications.remove_body']) {
      expect(spanish(key), isNot(english(key)), reason: key);
    }
    expect(english.maybe('notifications.event.something_new'), isNull);
    for (final key in ['mail', 'mail.help', 'mail.account', 'mail.account.help', 'mail.to', 'mail.to.help']) {
      expect(english.maybe('notifications.provider.$key'), isNotNull, reason: key);
      expect(spanish('notifications.provider.$key'), isNot(english('notifications.provider.$key')), reason: '$key is translated');
    }
  });

  test('a notifier is saved with every secret as the form holds it, so one left out is forgotten, and a row carries the placeholder as it came', () async {
    final link = _Link();
    final host = ControlNotificationsHost(HostControl.dialing(() async => link));
    await host.save('phone', 'ntfy', const {'topic': 'mine'}, const {'token': secretPlaceholder});
    await host.save('phone', 'ntfy', const {'topic': 'mine'}, const {});
    final kept = [for (final call in link.calls) if (call.method == 'notify/keep') call.params];
    expect(kept, [
      {'name': 'phone', 'values': {'token': secretPlaceholder}},
      {'name': 'phone', 'values': <String, Object?>{}},
    ]);
    final row = NotifierRow.parse({'name': 'phone', 'provider': 'ntfy', 'state': 'ready', 'settings': {'topic': 'mine', 'token': secretPlaceholder}});
    expect(row!.settings['token'], secretPlaceholder);
    await link.close();
  });

  for (final width in [390.0, 1200.0]) {
    testForm('the add dialog at $width wide with text at 200% fits and asks before what is written is thrown away', (tester) async {
      await _open(tester);
      await checkFormDialog(
        tester,
        width: width,
        open: () => revealAndTap(tester, find.byKey(const Key('add-notifier'))),
        dialog: find.byKey(const Key('add-notifier-dialog')),
        action: find.byKey(const Key('add-notifier-submit')),
        write: () => tester.enterText(find.byKey(const Key('notifier-name')), 'phone'),
      );
    });
  }
}
