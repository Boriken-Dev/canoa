// How a client says on the wire who answered a request, and what it reads of the host's record and of a request taken back.
import 'dart:convert';

import 'package:canoa_client/acp/answers.dart';
import 'package:canoa_client/acp/hub_wire.dart';
import 'package:test/test.dart';

/// The answer to `initialize` of a host that reads how an answer was given.
final String _host = jsonEncode({
  'jsonrpc': '2.0',
  'id': 0,
  'result': {
    'protocolVersion': 1,
    '_meta': {answersReadKey: true},
  },
});

String _ask(Object id, String call) => jsonEncode({
  'jsonrpc': '2.0',
  'id': id,
  'method': 'session/request_permission',
  'params': {
    'sessionId': 's1',
    'toolCall': {'toolCallId': call},
    'options': <Object>[],
  },
});

String _answer(Object id) => jsonEncode({
  'jsonrpc': '2.0',
  'id': id,
  'result': {
    'outcome': {'outcome': 'selected', 'optionId': 'once'},
  },
});

Map<String, Object?>? _claimOf(String message) {
  final result = (jsonDecode(message) as Map)['result'] as Map;
  return ((result['_meta'] as Map?)?[answerClaimKey] as Map?)?.cast<String, Object?>();
}

void main() {
  test('an answer says where it was given, and how, and is otherwise as it was', () {
    final wire = HubWire(device: const AnswerDevice('browser', 'Firefox'))
      ..incoming(_host)
      ..incoming(_ask(7, 'c1'))
      ..incoming(_ask(8, 'c2'));
    wire.claim('c2', how: 'rule', rule: 'ledger');
    final first = wire.outgoing(_answer(7));
    expect(_claimOf(first), {'how': 'person', 'device': 'browser', 'name': 'Firefox'});
    expect((jsonDecode(first) as Map)['result']['outcome'], {'outcome': 'selected', 'optionId': 'once'});
    expect(_claimOf(wire.outgoing(_answer(8))), {'how': 'rule', 'device': 'browser', 'name': 'Firefox', 'rule': 'ledger'});
  });

  test('what was done with a refusal goes with it, and a response to anything else is left alone', () {
    final wire = HubWire(device: const AnswerDevice('phone'))
      ..incoming(_host)
      ..incoming(_ask('a', 'c1'));
    wire.claim('c1', then: 'stop');
    expect(wire.outgoing(_answer('other')), _answer('other'));
    expect(_claimOf(wire.outgoing(_answer('a'))), {'how': 'person', 'device': 'phone', 'then': 'stop'});
    // Said once: the same id again is not a request this connection has open.
    expect(wire.outgoing(_answer('a')), _answer('a'));
  });

  test('a connection with no device says nothing of its answers', () {
    final held = answerDevice;
    answerDevice = null;
    addTearDown(() => answerDevice = held);
    final wire = HubWire()
      ..incoming(_host)
      ..incoming(_ask(1, 'c1'));
    expect(wire.outgoing(_answer(1)), _answer(1));
  });

  test('an agent with no host in between is answered with nothing added', () {
    final wire = HubWire(device: const AnswerDevice('phone'))
      ..incoming(jsonEncode({'jsonrpc': '2.0', 'id': 0, 'result': {'protocolVersion': 1, '_meta': <String, Object?>{}}}))
      ..incoming(_ask(1, 'c1'));
    wire.claim('c1', how: 'rule', rule: 'ledger');
    expect(wire.outgoing(_answer(1)), _answer(1));
  });

  test("the host's record of an answer is an event with who, what and when", () {
    final wire = HubWire();
    final events = <HubEvent>[];
    wire.events.listen(events.add);
    wire.incoming(jsonEncode({
      'jsonrpc': '2.0',
      'method': answeredMethod,
      'params': {
        'sessionId': 's1',
        'toolCallId': 'c1',
        'at': '2026-12-29T14:02:00Z',
        'outcome': {'outcome': 'selected', 'optionId': 'once'},
        'answered': {'how': 'person', 'via': 'extension', 'device': 'extension', 'name': 'Edge', 'kind': 'allow_once'},
      },
    }));
    final event = events.single as HubAnswered;
    expect(event.toolCallId, 'c1');
    expect(
      event.record,
      AnswerRecord(how: 'person', via: 'extension', device: 'extension', name: 'Edge', kind: 'allow_once', optionId: 'once', at: DateTime.utc(2026, 12, 29, 14, 2)),
    );
  });

  test("a request the agent takes back is an event about its tool call, and one already answered is not", () {
    final wire = HubWire(device: const AnswerDevice('app'));
    final events = <HubEvent>[];
    wire.events.listen(events.add);
    wire
      ..incoming(_ask(3, 'c1'))
      ..incoming(_ask(4, 'c2'));
    wire.outgoing(_answer(4));
    String cancel(int id) => jsonEncode({'jsonrpc': '2.0', 'method': r'$/cancel_request', 'params': {'requestId': id}});
    wire
      ..incoming(cancel(3))
      ..incoming(cancel(4));
    expect([for (final each in events) (each as HubWithdrawn).toolCallId], ['c1']);
  });
}
