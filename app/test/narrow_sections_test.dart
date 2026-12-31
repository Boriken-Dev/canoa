// A phone's window: every section has one button that opens the navigation, from the first frame, with a host that answers, one
// that has not yet, and one whose link ended; and Back goes to the section before.
@TestOn('vm')
library;

import 'dart:async';
import 'dart:convert';

import 'package:canoa/desktop/control_client.dart' show LinkEnded;
import 'package:canoa/desktop/host_tool.dart';
import 'package:canoa/session_store.dart';
import 'package:canoa/shell/canoa_layout.dart';
import 'package:caney/shell.dart' show SectionRail;
import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';

import 'fixtures/app_fixture.dart';
import 'fixtures/fake_host.dart';

/// The app's own host with a key that opens every section: For you, Usage and Secrets come with their grants.
final class _Host implements HostLink {
  _Host({this.silent = false});

  /// Whether what is asked waits for [answer], as of a host that is still starting.
  bool silent;
  final _waiting = <String>[];
  final _out = StreamController<String>.broadcast();

  void answer() {
    silent = false;
    final held = [..._waiting];
    _waiting.clear();
    for (final message in held) {
      unawaited(send(message));
    }
  }

  @override
  Stream<String> get messages => _out.stream;

  @override
  Future<void> send(String message) async {
    if (_out.isClosed) throw LinkEnded();
    if (silent) return _waiting.add(message);
    final request = jsonDecode(message) as Map<String, Object?>;
    final method = request['method']! as String;
    final Object? result = switch (method) {
      'host/grants' => {
        'grants': ['ledger.read', 'asks', 'usage', 'secrets', 'services', 'services.setup'],
      },
      'asks/watch' || 'notify/subscribe' => <String, Object?>{},
      'asks/list' => {'asks': <Object>[], 'total': 0},
      'skill/list' => {'skills': <String, Object>{}},
      _ => null,
    };
    _out.add(jsonEncode({
      'jsonrpc': '2.0',
      'id': request['id'],
      if (result == null) 'error': {'code': -32601, 'message': 'this host has no such method'} else 'result': result,
    }));
  }

  @override
  Future<void> close() => _out.close();

  /// The link to it: none once it has closed, as of a host that stopped.
  HostLink link(String name) {
    if (name != '@control' || _out.isClosed) throw StateError('no link to the host in this test: $name');
    return this;
  }
}

const _sections = ['conversations', 'asks', 'hosts', 'terminal', 'usage', 'secrets', 'loadouts', 'store', 'settings'];

/// The buttons that open the navigation and can be pressed.
final _menu = find.byKey(const ValueKey('open-navigation')).hitTestable();

Future<void> _app(WidgetTester tester, Size size, {_Host? host, CanoaLayout? layout}) async {
  final link = host ?? _Host();
  await pumpApp(
    tester,
    SessionStore(),
    size: size,
    layout: layout,
    host: linkedHost(link.link),
  );
  await frames(tester);
}

/// The frame's drawer, which holds the rail of sections.
ScaffoldState _frame(WidgetTester tester) => tester.stateList<ScaffoldState>(find.byType(Scaffold)).first;

Future<void> _close(WidgetTester tester) async {
  if (find.byType(SectionRail).evaluate().isEmpty) return;
  _frame(tester).closeDrawer();
  await frames(tester);
}

/// Chooses [section] in the drawer, opened by hand so that a page without the button does not end the walk.
Future<void> _go(WidgetTester tester, String section) async {
  _frame(tester).openDrawer();
  await frames(tester);
  final entry = find.byKey(ValueKey('section $section'));
  await tester.ensureVisible(entry);
  await frames(tester);
  await tester.tap(entry);
  await frames(tester);
  // A section with an index keeps the drawer open for a choice in it.
  await _close(tester);
}

void main() {
  for (final size in const [Size(390, 844), Size(360, 640)]) {
    testWidgets('every section of a ${size.width.round()}x${size.height.round()} window has one button that opens the navigation', (tester) async {
      await _app(tester, size);
      final wrong = <String>[];
      for (final section in [..._sections.skip(1), _sections.first]) {
        await _go(tester, section);
        final buttons = _menu.evaluate().length;
        if (buttons != 1) {
          wrong.add('$section shows $buttons');
          continue;
        }
        await tester.tap(_menu);
        await frames(tester);
        if (find.byType(SectionRail).evaluate().length != 1) wrong.add('$section: the button does not open the navigation');
        await _close(tester);
      }
      expect(wrong, isEmpty);
    });
  }

  for (final section in _sections) {
    testWidgets('$section, kept from the last visit, has the way out from the first frame and before the host answers', (tester) async {
      final host = _Host(silent: true);
      int? first;
      tester.binding.addPostFrameCallback((_) => first = _menu.evaluate().length);
      await _app(tester, const Size(390, 844), host: host, layout: CanoaLayout()..select(section));
      expect(first, 1, reason: 'the first frame');
      expect(_menu, findsOneWidget, reason: 'with no answer from the host');
      host.answer();
      await frames(tester);
      expect(_menu, findsOneWidget, reason: 'once it has answered');
    });
  }

  testWidgets('Usage keeps the way out when the link to the host ends', (tester) async {
    final host = _Host();
    await _app(tester, const Size(360, 640), host: host);
    await _go(tester, 'usage');
    // Not awaited: the stream's end is delivered by the frames below.
    unawaited(host.close());
    await frames(tester);
    expect(_menu, findsOneWidget);
    await tester.tap(_menu);
    await frames(tester);
    expect(find.byType(SectionRail), findsOneWidget);
  });

  testWidgets('Back goes to the section shown before, and from the first of them to Conversations', (tester) async {
    await _app(tester, const Size(390, 844));
    Future<bool> back() async {
      final taken = await tester.binding.handlePopRoute();
      await frames(tester);
      return taken;
    }

    final settings = find.byKey(const Key('settings-search')).hitTestable();
    final usage = find.byKey(const Key('usage-view')).hitTestable();
    await _go(tester, 'settings');
    await _go(tester, 'usage');
    expect(usage, findsOneWidget);
    expect(await back(), isTrue);
    expect(settings, findsOneWidget);
    expect(await back(), isTrue);
    expect(find.byTooltip('Sessions').hitTestable(), findsOneWidget);
    expect(await back(), isFalse, reason: 'nowhere to go: the system takes it');
  });
}
