// How a client says who answered a request, and what it reads of the host's record.
import 'dart:convert';

import 'package:canoa_client/acp/answers.dart';
import 'package:canoa_client/acp/hub_wire.dart';
import 'package:test/test.dart';

/// The answer to `initialize` of a host, one that reads how an answer was given or not.
String _host({bool reads = true}) => jsonEncode({
  'jsonrpc': '2.0',
  'id': 0,
  'result': {
    'protocolVersion': 1,
    '_meta': {if (reads) answersReadKey: true},
  },
});

void main() {
  test('an answer says where it was given, how, and what was done with a refusal', () {
    final wire = HubWire(device: const AnswerDevice('browser', 'Firefox'))..incoming(_host());
    expect(wire.answerMeta(), {
      answerClaimKey: {'how': 'person', 'device': 'browser', 'name': 'Firefox'},
    });
    expect(wire.answerMeta(how: 'rule', rule: 'ledger'), {
      answerClaimKey: {'how': 'rule', 'device': 'browser', 'name': 'Firefox', 'rule': 'ledger'},
    });
    expect(wire.answerMeta(then: 'stop'), {
      answerClaimKey: {'how': 'person', 'device': 'browser', 'name': 'Firefox', 'then': 'stop'},
    });
  });

  test('a connection with no device says nothing of its answers', () {
    final held = answerDevice;
    answerDevice = null;
    addTearDown(() => answerDevice = held);
    expect((HubWire()..incoming(_host())).answerMeta(), isNull);
  });

  test('an agent with no host in between is told nothing', () {
    final wire = HubWire(device: const AnswerDevice('phone'));
    expect(wire.answerMeta(), isNull);
    wire.incoming(_host(reads: false));
    expect(wire.answerMeta(), isNull);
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

}
