import 'dart:async';
import 'dart:convert';

import 'package:canoa/desktop/host_tool.dart' show HostLink;
import 'package:canoa/ledger/session_ledger.dart';
import 'package:canoa/session_store.dart';
import 'package:canoa_client/ledger/host_conversation.dart';
import 'package:caney/one_app.dart';
import 'package:flutter_test/flutter_test.dart';

import 'fixtures/app_fixture.dart';
import 'fixtures/options_agent.dart';

const _first = HostConversation('Scripted', 'first');
const _second = HostConversation('Scripted', 'second');

void main() {
  testWidgets('first and second desktop starts attach to the named host sessions', (tester) async {
    final starts = StreamController<SecondStart>();
    addTearDown(starts.close);
    final store = SessionStore(ledger: SessionLedger(MemoryLedgerBackend()));
    final agent = OptionsAgent();

    await pumpApp(
      tester, store, openIn: false,
      arguments: ['--conversation', _first.key], starts: starts.stream,
      linked: (name) => name == '@control' ? _Control([_first, _second]) : agent.openLink(name),
    );
    await until(tester, () => store.selected?.remoteSessionId == 'first', 'the first attached session');
    expect(store.selected?.peerId, 'local:Scripted');
    var taken = false;
    starts.add(SecondStart(
      args: ['--conversation', _second.key],
      folder: '/work',
      token: null,
      take: () async => taken = true,
      refuse: (why) => fail(why),
    ));
    await until(tester, () => store.selected?.remoteSessionId == 'second', 'the second attached session');
    expect(taken, isTrue);
    expect(store.sessions.map((session) => session.remoteSessionId), containsAll(['first', 'second']));
    await finish(tester);
  });

  testWidgets('a page link for an unknown session says so in one line', (tester) async {
    const missing = HostConversation('Scripted', 'unknown');
    await pumpApp(
      tester, SessionStore(), openIn: false,
      address: missing.at('https://host.test/'),
      linked: (name) => name == '@control' ? _Control([]) : throw StateError(name),
    );
    expect(find.text('Could not open that conversation: The session could not be found.'), findsOneWidget);
    await finish(tester);
  });
}

final class _Control implements HostLink {
  _Control(this.running);

  final List<HostConversation> running;
  final _messages = StreamController<String>();

  @override
  Stream<String> get messages => _messages.stream;

  @override
  Future<void> send(String line) async {
    final call = jsonDecode(line) as Map;
    _messages.add(jsonEncode({
      'jsonrpc': '2.0', 'id': call['id'],
      'result': {
        if (call['method'] == 'sessions/running')
          'sessions': [
            for (final item in running)
              {'entry': item.entry, 'session': item.session, 'cwd': '/work/repo', 'cursor': '0'},
          ],
      },
    }));
  }

  @override
  Future<void> close() => _messages.close();
}
