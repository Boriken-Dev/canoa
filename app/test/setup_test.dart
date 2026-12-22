// What the host needs set up, as the app shows it: the first-start screen (a secret typed with no echo and forgotten once the host
// has it), the banner and the Setup needed page. The scenes are goldens drawn with the test font; with CANOA_SAMPLES_DIR set they
// are written with real fonts for the UI reference.
import 'dart:convert';
import 'dart:typed_data';

import 'package:material_ui/material_ui.dart';
import 'package:flutter_test/flutter_test.dart';

import 'package:canoa/desktop/control_client.dart' show ControlFailed;
import 'package:canoa/l10n/app_text.dart';
import 'package:canoa/l10n/base_text.dart' show baseStrings;
import 'package:canoa/settings/local_file.dart';
import 'package:canoa/setup/setup_controller.dart';
import 'package:canoa/setup/setup_views.dart';

const _password = 'hunter2-made-up';

Map<String, Object?> _need(
  String id, {
  String owner = 'proxy',
  String ownerTitle = 'Local proxy',
  String title = "The upstream proxy's password",
  String kind = 'secret',
  String state = 'unmet',
  bool required = false,
  List<String> blocks = const ['daemon:proxy/proxy'],
  String? detail = 'The local proxy logs in to the upstream proxy with it.',
  Map<String, Object?>? schema,
}) => {
  'id': id,
  'owner': owner,
  'owner_title': ownerTitle,
  'title': title,
  'kind': kind,
  'target': 'corp_pw',
  'blocks': blocks,
  'required': required,
  'state': state,
  'detail': ?detail,
  'schema': ?schema,
};

/// What a need that takes a file of the person's own device carries.
const _fileSchema = {'type': 'string', 'format': 'binary'};

/// A host that answers `setup/*` from the needs it holds: a secret answered is met, and the phase follows.
final class _Host {
  _Host(this.phase, this.needs);

  String phase;
  List<Map<String, Object?>> needs;
  final calls = <(String, Map<String, Object?>)>[];

  Map<String, Object?> state() => {
    'phase': phase,
    'needs': needs,
    'blocked': [
      for (final need in needs)
        if (need['state'] != 'met') for (final what in need['blocks'] as List) {'what': what, 'why': 'it needs ${need['title']}'},
    ],
    'revision': '${needs.map((need) => need['state']).join()}$phase',
  };

  Future<Object?> call(String method, Map<String, Object?> params) async {
    calls.add((method, params));
    switch (method) {
      case 'setup/state':
        return state();
      case 'setup/submit':
        final values = params['values'] as Map;
        if (values['value'] == 'wrong') throw ControlFailed(-32002, 'that is not the password');
        needs = [for (final need in needs) need['id'] == params['need'] ? {...need, 'state': 'met'} : need];
        if (needs.every((need) => need['state'] == 'met')) phase = 'ready';
        return {'result': 'stored', 'state': state()};
      case 'setup/skip':
        needs = [for (final need in needs) need['id'] == params['need'] ? {...need, 'state': 'skipped'} : need];
        if (needs.every((need) => need['state'] != 'unmet')) phase = 'ready';
        return {'result': 'skipped', 'state': state()};
    }
    throw ControlFailed(-32601, 'no such method');
  }
}

Future<SetupController> _controller(_Host host) async {
  final controller = SetupController(host.call);
  await controller.refresh();
  return controller;
}

Widget _app(Widget home) => MaterialApp(
  debugShowCheckedModeBanner: false,
  theme: ThemeData(useMaterial3: true),
  home: AppTextHost(language: 'en', child: home),
);

void _size(WidgetTester tester, Size size) {
  tester.view.physicalSize = size;
  tester.view.devicePixelRatio = 1;
  addTearDown(tester.view.reset);
}

void main() {
  test('every word of the setup screens is in English and in Spanish', () {
    final english = baseStrings['en']!.keys.where((key) => key.startsWith('setup.')).toSet();
    final spanish = baseStrings['es']!.keys.where((key) => key.startsWith('setup.')).toSet();
    expect(english, isNotEmpty);
    expect(spanish, english);
  });

  testWidgets('the first start asks for the secret with no echo and forgets it once the host has it', (tester) async {
    final host = _Host('first_start', [_need('proxy.upstream_password')]);
    final controller = await _controller(host);
    await tester.pumpWidget(_app(SetupGate(controller: controller, child: const Text('home'))));
    expect(find.byKey(const Key('first-start')), findsOneWidget);
    expect(find.text('home'), findsNothing);
    expect(find.byKey(const Key('first-start-step')), findsOneWidget);
    expect(find.text("The upstream proxy's password"), findsWidgets);
    expect(find.byKey(const Key('setup-keeps-proxy.upstream_password')), findsOneWidget);

    final field = find.byKey(const Key('setup-field-proxy.upstream_password'));
    final input = tester.widget<TextField>(field);
    expect(input.obscureText, isTrue, reason: 'a secret is typed with no echo');
    expect(input.enableSuggestions, isFalse);
    await tester.enterText(field, _password);
    await tester.tap(find.byKey(const Key('setup-save-proxy.upstream_password')));
    await tester.pumpAndSettle();

    final submit = host.calls.singleWhere((call) => call.$1 == 'setup/submit');
    expect(submit.$2, {'need': 'proxy.upstream_password', 'values': {'value': _password}});
    // The host took the secret, which was all the first start asked: the home shows, and nothing on it holds what was typed.
    expect(find.byKey(const Key('first-start')), findsNothing);
    expect(find.text('home'), findsOneWidget);
    expect(find.textContaining(_password), findsNothing);
    expect(find.byType(EditableText), findsNothing);
    expect(jsonEncode(host.state()), isNot(contains(_password)));
    controller.dispose();
  });

  testWidgets('a refusal is shown in the host\'s words and the secret is not echoed in it', (tester) async {
    final host = _Host('first_start', [_need('proxy.upstream_password', kind: 'unlock')]);
    final controller = await _controller(host);
    await tester.pumpWidget(_app(SetupGate(controller: controller, child: const Text('home'))));
    await tester.enterText(find.byKey(const Key('setup-field-proxy.upstream_password')), 'wrong');
    await tester.tap(find.byKey(const Key('setup-save-proxy.upstream_password')));
    await tester.pumpAndSettle();
    expect(find.byKey(const Key('setup-problem-proxy.upstream_password')), findsOneWidget);
    expect(find.text('that is not the password'), findsOneWidget);
    expect(find.byWidgetPredicate((widget) => widget is Text && (widget.data ?? '').contains('wrong\'')), findsNothing, reason: 'what was typed is not shown back');
    controller.dispose();
  });

  int reads(_Host host) => host.calls.where((call) => call.$1 == 'setup/state').length;

  testWidgets('the gate reads the host on what the host pushes, and on a timer only until it pushes', (tester) async {
    final host = _Host('needed', [_need('proxy.upstream_password')]);
    final controller = await _controller(host);
    await tester.pumpWidget(_app(SetupGate(controller: controller, child: const Text('home'))));
    expect(reads(host), greaterThan(1), reason: 'the first read, and the one the gate starts with');
    expect(find.byKey(const Key('setup-banner')), findsOneWidget);

    // The host has pushed to this app: no timer from now on.
    controller.pushing();
    await tester.pump();
    final at = reads(host);
    await tester.pump(const Duration(minutes: 10));
    expect(reads(host), at, reason: 'nothing is read for nothing');

    // A push is one read, and shows what the host says now.
    host.needs = [for (final need in host.needs) {...need, 'state': 'met'}];
    host.phase = 'ready';
    controller.heard();
    await tester.pump();
    await tester.pump();
    expect(reads(host), at + 1);
    expect(find.byKey(const Key('setup-banner')), findsNothing);

    await tester.pumpWidget(const SizedBox.shrink());
    controller.dispose();
  });

  testWidgets('with no push from the host the gate reads on the slow timer, which ends with it', (tester) async {
    final host = _Host('needed', [_need('proxy.upstream_password')]);
    final controller = await _controller(host);
    await tester.pumpWidget(_app(SetupGate(controller: controller, child: const Text('home'))));
    final start = reads(host);
    await tester.pump(const Duration(seconds: 59));
    expect(reads(host), start, reason: 'not before the minute');
    await tester.pump(const Duration(seconds: 2));
    expect(reads(host), start + 1);
    await tester.pumpWidget(const SizedBox.shrink());
    final after = host.calls.length;
    await tester.pump(const Duration(minutes: 5));
    expect(host.calls.length, after, reason: 'it reads no more once the gate is gone');
    controller.dispose();
  });

  testWidgets('a person who would rather do it later gets the home, with the banner while it waits', (tester) async {
    final host = _Host('first_start', [_need('proxy.upstream_password')]);
    final controller = await _controller(host);
    await tester.pumpWidget(_app(SetupGate(controller: controller, child: const Text('home'))));
    await tester.tap(find.byKey(const Key('setup-later')));
    await tester.pumpAndSettle();
    expect(find.text('home'), findsOneWidget);
    expect(find.byKey(const Key('first-start')), findsNothing);
    controller.dispose();
  });

  testWidgets('a need after the first start is a banner on the home and a Setup needed page, which answers it', (tester) async {
    final host = _Host('needed', [_need('proxy.upstream_password')]);
    final controller = await _controller(host);
    await tester.pumpWidget(_app(SetupGate(controller: controller, child: const Text('home'))));
    expect(find.text('home'), findsOneWidget);
    expect(find.byKey(const Key('setup-banner')), findsOneWidget);
    expect(find.text('1 to set up before everything can start'), findsOneWidget);

    await tester.tap(find.byKey(const Key('setup-review')));
    await tester.pumpAndSettle();
    expect(find.byKey(const Key('setup-needed-page')), findsOneWidget);
    expect(find.byKey(const Key('setup-stopped-daemon:proxy/proxy')), findsOneWidget);
    await tester.enterText(find.byKey(const Key('setup-field-proxy.upstream_password')), _password);
    await tester.tap(find.byKey(const Key('setup-save-proxy.upstream_password')));
    await tester.pumpAndSettle();
    expect(find.byKey(const Key('setup-none')), findsOneWidget);
    expect(find.textContaining(_password), findsNothing);
    controller.dispose();
  });

  testWidgets('a need that is not required may be left and one that is may not', (tester) async {
    final host = _Host('needed', [
      _need('proxy.area', title: 'The area', kind: 'setting', blocks: const []),
      _need('proxy.upstream_password', required: true),
    ]);
    final controller = await _controller(host);
    await tester.pumpWidget(_app(SetupNeededPage(controller: controller)));
    expect(find.byKey(const Key('setup-skip-proxy.upstream_password')), findsNothing);
    await tester.tap(find.byKey(const Key('setup-skip-proxy.area')));
    await tester.pumpAndSettle();
    expect(host.calls.last.$1, 'setup/skip');
    expect(find.byKey(const Key('setup-left-proxy.area')), findsOneWidget);
    controller.dispose();
  });

  testWidgets('an unlock and a sign-in are answered by the dialogs the app has', (tester) async {
    final host = _Host('needed', [
      _need('canoa.unlock.work', owner: 'canoa', ownerTitle: 'Canoa', title: 'Unlock work', kind: 'unlock', blocks: const ['secrets:work'], detail: null),
      _need('proxy.account', kind: 'sign_in', title: 'Sign in to work', blocks: const []),
    ]);
    final controller = await _controller(host);
    final opened = <String>[];
    await tester.pumpWidget(
      _app(
        SetupNeededPage(
          controller: controller,
          onUnlock: (need) async => opened.add('unlock ${need.id}'),
          onSignIn: (need) async => opened.add('sign-in ${need.id}'),
        ),
      ),
    );
    await tester.tap(find.byKey(const Key('setup-unlock-canoa.unlock.work')));
    await tester.tap(find.byKey(const Key('setup-sign-in-proxy.account')));
    await tester.pump();
    expect(opened, ['unlock canoa.unlock.work', 'sign-in proxy.account']);
    controller.dispose();
  });

  testWidgets('a route need opens the route settings, never an account sign-in', (tester) async {
    final host = _Host('needed', [
      _need('proxy.tunnel', kind: 'route', title: 'The office tunnel', blocks: const []),
    ]);
    final controller = await _controller(host);
    final opened = <String>[];
    await tester.pumpWidget(
      _app(
        SetupNeededPage(
          controller: controller,
          onSignIn: (need) async => opened.add('sign-in ${need.id}'),
          onRoute: (need) async => opened.add('route ${need.id}'),
        ),
      ),
    );
    expect(find.byKey(const Key('setup-sign-in-proxy.tunnel')), findsNothing);
    await tester.tap(find.byKey(const Key('setup-route-proxy.tunnel')));
    await tester.pump();
    expect(opened, ['route proxy.tunnel']);
    controller.dispose();
  });

  testWidgets('a route need with no settings to open says where to set it up', (tester) async {
    final host = _Host('needed', [
      _need('proxy.tunnel', kind: 'route', title: 'The office tunnel', blocks: const []),
    ]);
    final controller = await _controller(host);
    await tester.pumpWidget(_app(SetupNeededPage(controller: controller)));
    expect(find.byKey(const Key('setup-route-note-proxy.tunnel')), findsOneWidget);
    expect(find.byKey(const Key('setup-route-proxy.tunnel')), findsNothing);
    controller.dispose();
  });

  testWidgets('a host with no setup method has nothing to set up', (tester) async {
    final controller = SetupController((method, params) async => throw ControlFailed(-32601, 'no such method'));
    await controller.refresh();
    expect(controller.state.phase, SetupPhase.ready);
    controller.dispose();
  });

  test('the state is read again while the controller watches, and the watch ends with it', () async {
    final host = _Host('needed', [_need('proxy.upstream_password')]);
    final controller = SetupController(host.call)..watch(const Duration(milliseconds: 50));
    await Future<void>.delayed(const Duration(milliseconds: 20));
    expect(controller.state.unmet, hasLength(1));
    host.needs = [for (final need in host.needs) {...need, 'state': 'met'}];
    host.phase = 'ready';
    await Future<void>.delayed(const Duration(milliseconds: 200));
    expect(controller.state.phase, SetupPhase.ready);
    controller.dispose();
  });

  group('a secret that takes a file', () {
    late PickedFile Function() chosen;
    late Future<PickedFile?> Function(BuildContext context) before;

    setUp(() {
      before = localFilePicker;
      final bytes = Uint8List.fromList([0x30, 0x82, 0x01, 0xFF, 0x00, 0x80, 0xFE, ...List.filled(2048, 7)]);
      chosen = () => (name: 'office.p12', bytes: bytes);
      localFilePicker = (_) async => chosen();
    });
    tearDown(() => localFilePicker = before);

    for (final (where, needed) in [('the first-start screen', 'first_start'), ('the Setup needed page', 'needed')]) {
      testWidgets('is answered with the file on $where, and the bytes are in no text of the screen', (tester) async {
        final host = _Host(needed, [_need('proxy.identity_1', title: 'The client identity', schema: _fileSchema, required: true)]);
        final controller = await _controller(host);
        final home = needed == 'needed' ? SetupNeededPage(controller: controller) : SetupGate(controller: controller, child: const Text('home'));
        await tester.pumpWidget(_app(home));
        expect(find.byKey(const Key('setup-file-proxy.identity_1')), findsOneWidget);
        expect(find.text('No file chosen'), findsOneWidget);

        await tester.tap(find.byKey(const Key('setup-pick-proxy.identity_1')));
        await tester.pumpAndSettle();
        expect(find.text('office.p12 (2.0 KiB)'), findsOneWidget, reason: 'the name and the size are shown');

        await tester.tap(find.byKey(const Key('setup-save-proxy.identity_1')));
        await tester.pumpAndSettle();
        final submit = host.calls.singleWhere((call) => call.$1 == 'setup/submit');
        expect(submit.$2['need'], 'proxy.identity_1');
        expect(submit.$2['values'], {'file': base64Encode(chosen().bytes)}, reason: 'the bytes go as base64, in place of a value');
        expect(find.textContaining(base64Encode(chosen().bytes).substring(0, 16)), findsNothing);
        controller.dispose();
      });
    }

    testWidgets('is asked for a file or a value when neither is given, and a typed value still goes as a value', (tester) async {
      final host = _Host('needed', [_need('proxy.identity_1', schema: _fileSchema, required: true)]);
      final controller = await _controller(host);
      await tester.pumpWidget(_app(SetupNeededPage(controller: controller)));
      await tester.tap(find.byKey(const Key('setup-save-proxy.identity_1')));
      await tester.pumpAndSettle();
      expect(find.text('Choose a file or type a value first.'), findsOneWidget);
      expect(host.calls.where((call) => call.$1 == 'setup/submit'), isEmpty);

      await tester.enterText(find.byKey(const Key('setup-field-proxy.identity_1')), 'MIIB-pasted');
      await tester.tap(find.byKey(const Key('setup-save-proxy.identity_1')));
      await tester.pumpAndSettle();
      expect(host.calls.singleWhere((call) => call.$1 == 'setup/submit').$2['values'], {'value': 'MIIB-pasted'});
      controller.dispose();
    });

    testWidgets('is offered only by a need that asks for one', (tester) async {
      final host = _Host('needed', [
        _need('proxy.upstream_password', required: true),
        _need('proxy.identity_1', schema: _fileSchema, required: true),
      ]);
      final controller = await _controller(host);
      await tester.pumpWidget(_app(SetupNeededPage(controller: controller)));
      expect(find.byKey(const Key('setup-pick-proxy.identity_1')), findsOneWidget);
      expect(find.byKey(const Key('setup-pick-proxy.upstream_password')), findsNothing);
      controller.dispose();
    });
  });

  for (final (label, size) in [('desktop', const Size(1100, 800)), ('phone', const Size(390, 800))]) {
    testWidgets('the first-start screen, $label', (tester) async {
      _size(tester, size);
      final host = _Host('first_start', [
        _need('proxy.upstream_password', required: true),
        _need('proxy.area', title: 'The area', kind: 'setting', blocks: const [], detail: 'Which part of the network the proxy serves.'),
      ]);
      final controller = await _controller(host);
      await tester.pumpWidget(_app(SetupGate(controller: controller, child: const Text('home'))));
      await tester.enterText(find.byKey(const Key('setup-field-proxy.upstream_password')), _password);
      FocusManager.instance.primaryFocus?.unfocus();
      await tester.pumpAndSettle();
      await expectLater(find.byType(MaterialApp), matchesGoldenFile('goldens/setup_first_start_$label.png'));
      controller.dispose();
    });

    testWidgets('the Setup needed page with its banner, $label', (tester) async {
      _size(tester, size);
      final host = _Host('needed', [_need('proxy.upstream_password', required: true)]);
      final controller = await _controller(host);
      await tester.pumpWidget(_app(SetupGate(controller: controller, child: const Scaffold(body: Center(child: Text('home'))))));
      await expectLater(find.byType(MaterialApp), matchesGoldenFile('goldens/setup_banner_$label.png'));
      await tester.tap(find.byKey(const Key('setup-review')));
      await tester.pumpAndSettle();
      await expectLater(find.byType(MaterialApp), matchesGoldenFile('goldens/setup_needed_$label.png'));
      controller.dispose();
    });
  }
}
