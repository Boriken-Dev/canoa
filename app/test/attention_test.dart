// The host decides which events happen, who is told and what a notice says; the app shows a notice the host pushed, and tells the host
// which conversation the person is looking at. A conversation that needs the person is also marked on its row.
import 'dart:async';
import 'dart:convert';

import 'package:canoa/attention/host_notices.dart';
import 'package:canoa/attention/notifier.dart';
import 'package:canoa/config/canoa_config.dart';
import 'package:canoa/desktop/host_control.dart';
import 'package:canoa/desktop/host_tool.dart';
import 'package:flutter/foundation.dart';
import 'package:flutter_test/flutter_test.dart';

final class _Notifier implements Notifier {
  final shown = <({String title, String body, String sessionId})>[];
  final withdrawn = <String>[];
  void Function(String)? open;

  @override
  Future<void> initialize(void Function(String sessionId) onOpen) async => open = onOpen;
  @override
  bool get asks => false;
  @override
  String? get problem => null;
  @override
  Future<bool> requestPermission() async => true;
  @override
  void withdraw(String sessionId) => withdrawn.add(sessionId);
  @override
  void dispose() {}
  @override
  VoidCallback watchAttention(ValueListenable<bool> attended, void Function(bool attended) onChange) => followAttention(attended, onChange);
  @override
  Future<void> show({required String title, required String body, required String sessionId}) async =>
      shown.add((title: title, body: body, sessionId: sessionId));
}

/// A control link that answers every request with an empty result, keeps what was asked and pushes what a test says.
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

  void push(String method, Map<String, Object?> params) => inbox.add(jsonEncode({'jsonrpc': '2.0', 'method': method, 'params': params}));

  void notice(Map<String, Object?> params) => inbox.add(jsonEncode({'jsonrpc': '2.0', 'method': 'notify/notice', 'params': params}));

  List<Object?> told(String method) => [for (final call in calls) if (call.method == method) call.params];
}

Future<void> _settle() => Future<void>.delayed(const Duration(milliseconds: 30));

/// Whether the app's windows say the person is at the app, and whether anything still listens to that.
final class _Attended extends ValueNotifier<bool> {
  _Attended(super.value);

  bool get listened => hasListeners;
}

void main() {
  test('what the host pushes about its setup, and each time the link is made, reach the app without a notice shown', () async {
    final link = _Link();
    final notifier = _Notifier();
    var attached = 0, moved = 0, extensions = 0;
    final notices = HostNotices(
      control: HostControl.dialing(() async => link),
      notifier: notifier,
      language: () => 'en',
      localSession: (_) => null,
      onAttached: () => attached++,
      onSetupChanged: () => moved++,
      onExtensionsChanged: () => extensions++,
    );
    notices.start();
    await Future<void>.delayed(const Duration(milliseconds: 200));
    expect(link.told('notify/subscribe'), isNotEmpty);
    expect(attached, 1, reason: 'the link is made and subscribed');
    link.push('setup/changed', {'phase': 'needed', 'revision': 'r1', 'unmet': 1});
    await _settle();
    expect(moved, 1);
    link.push('extensions/changed', {'generation': 2, 'added': ['sample'], 'removed': <String>[]});
    await _settle();
    expect(extensions, 1, reason: 'the lists the app keeps of the host are read again');
    expect(moved, 1);
    expect(notifier.shown, isEmpty, reason: 'a window\'s own business is not a notice');
    await notices.stop();
    await link.close();
  });

  group('the host\'s notices', () {
    late _Link link;
    late _Notifier notifier;
    late HostNotices notices;
    final sessions = {'remote-1': (id: 'local-1', title: 'Fix\nthe build')};

    setUp(() async {
      link = _Link();
      notifier = _Notifier();
      notices = HostNotices(
        control: HostControl.dialing(() async => link),
        notifier: notifier,
        language: () => 'es',
        localSession: (remote) => sessions[remote],
      );
      notices.start();
      await _settle();
    });

    tearDown(() async {
      await notices.stop();
      await link.close();
    });

    test('the app asks for notices in its language and the host\'s words are shown as they are', () async {
      expect(link.told('notify/subscribe'), [
        {'language': 'es'},
      ]);
      link.notice({
        'id': 'n1', 'event': 'permission', 'title': 'Fix the build', 'body': 'Claude asks leave to use a tool', 'urgency': 'high',
        'session': {'id': 'remote-1', 'title': 'Fix the build', 'agent': 'Claude'},
      });
      await _settle();
      final shown = notifier.shown.single;
      expect(shown.title, 'Fix the build');
      expect(shown.body, 'Claude asks leave to use a tool');
      expect(shown.sessionId, 'local-1', reason: 'the conversation of this app, so choosing it opens that one');
    });

    test('a conversation the host knew by no title is called what this app calls it, on one line', () async {
      link.notice({
        'id': 'n2', 'event': 'finished', 'title': 'A conversation', 'body': 'Claude finished its turn',
        'session': {'id': 'remote-1', 'title': null, 'agent': 'Claude'},
      });
      await _settle();
      expect(notifier.shown.single.title, 'Fix the build');
    });

    test('a notice about the host, or a session this app does not have, is still shown', () async {
      link.notice({'id': 'n3', 'event': 'host_updated', 'title': 'Canoa', 'body': 'The host was updated 1.2', 'session': null});
      link.notice({
        'id': 'n4', 'event': 'failed', 'title': 'A conversation', 'body': 'x', 'session': {'id': 'elsewhere', 'title': null},
      });
      await _settle();
      expect(notifier.shown.map((each) => each.sessionId), ['', 'elsewhere']);
    });

    test('a notice is taken back once its conversation is in front of the person, and only then', () async {
      link.notice({
        'id': 'n5', 'event': 'question', 'title': 'Fix the build', 'body': 'Claude asks a question',
        'session': {'id': 'remote-1', 'title': 'Fix the build', 'agent': 'Claude'},
      });
      await _settle();
      expect(notifier.shown.single.sessionId, 'local-1');
      notices.selected = 'remote-1';
      await _settle();
      expect(notifier.withdrawn, isEmpty, reason: 'selected while the person is away: still waiting for them');
      notices.selected = 'remote-2';
      notices.focused = true;
      await _settle();
      expect(notifier.withdrawn, isEmpty, reason: 'at the app, in front of another conversation');
      notices.selected = 'remote-1';
      await _settle();
      expect(notifier.withdrawn, ['local-1']);
      notices.focused = false;
      notices.focused = true;
      await _settle();
      expect(notifier.withdrawn, ['local-1'], reason: 'taken back once');
    });

    test('the conversation the person looks at is reported while the window is focused, and none otherwise', () async {
      notices.selected = 'remote-1';
      await _settle();
      expect(link.told('notify/attended'), isEmpty, reason: 'the window is not focused yet');
      notices.focused = true;
      await _settle();
      expect(link.told('notify/attended').last, {'session': 'remote-1'});
      notices.selected = 'remote-2';
      await _settle();
      expect(link.told('notify/attended').last, {'session': 'remote-2'});
      notices.focused = false;
      await _settle();
      expect(link.told('notify/attended').last, {'session': null});
      final count = link.told('notify/attended').length;
      notices.focused = false;
      await _settle();
      expect(link.told('notify/attended'), hasLength(count), reason: 'a report that says nothing new is not sent');
    });

    test('whether the person is at the app is what the app\'s windows say, followed until the notifier lets go', () async {
      final attended = _Attended(false);
      addTearDown(attended.dispose);
      notices.selected = 'remote-1';
      final stop = notifier.watchAttention(attended, (value) => notices.focused = value);
      await _settle();
      expect(link.told('notify/attended'), isEmpty, reason: 'away from every window: no conversation is looked at, so the host notifies');
      attended.value = true;
      await _settle();
      expect(link.told('notify/attended').last, {'session': 'remote-1'}, reason: 'at a window: the host does not notify about this one');
      attended.value = false;
      await _settle();
      expect(link.told('notify/attended').last, {'session': null});
      stop();
      expect(attended.listened, isFalse, reason: 'the listener goes with the notifier');
      final count = link.told('notify/attended').length;
      attended.value = true;
      await _settle();
      expect(link.told('notify/attended'), hasLength(count));
    });
  });

  test('attention is told at once and on each change, and no more once let go', () {
    final attended = _Attended(true);
    addTearDown(attended.dispose);
    final told = <bool>[];
    final stop = followAttention(attended, told.add);
    expect(told, [true]);
    attended.value = false;
    attended.value = true;
    expect(told, [true, false, true]);
    stop();
    expect(attended.listened, isFalse);
    attended.value = false;
    expect(told, [true, false, true]);
  });

  test('canoa.cfg holds the host\'s [notifications] table as it found it, and the app has no field of its own for it', () {
    const text = '[notifications]\npermission = ["desktop", "phone"]\nfinished = []\n'
        '[notifications.notifiers.phone]\nprovider = "ntfy"\n';
    final written = CanoaConfig.parse(text).documentToWrite;
    expect(written['notifications'], {
      'permission': ['desktop', 'phone'],
      'finished': <Object?>[],
      'notifiers': {'phone': {'provider': 'ntfy'}},
    });
    expect(CanoaConfig.ownTables, isNot(contains('notifications')));
    expect(CanoaConfig.parse('').documentToWrite.containsKey('notifications'), isFalse, reason: 'a config that names none writes none');
  });
}
