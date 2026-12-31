/// A host's `asks` service in memory, spoken to over control links as the real one is: it keeps each ask as the wire has it, refuses a
/// change that names an old revision, and pushes `asks/changed` to the links that subscribed.
library;

import 'dart:async';
import 'dart:convert';

import 'package:canoa_client/asks/asks_host.dart';
import 'package:canoa_client/control/control_client.dart' show LinkEnded;
import 'package:canoa_client/control/host_control.dart';
import 'package:canoa_client/control/host_link.dart';

/// An ask as `asks/read` gives it.
Map<String, Object?> wireAsk(
  String id, {
  String title = 'Which database?',
  String state = 'open',
  int revision = 1,
  List<(String, String)> choices = const [('1', 'SQLite'), ('2', 'PostgreSQL')],
  String session = 's1',
  String workspace = 'c:/work/shop',
  int at = 1000,
}) => {
  'id': id,
  'title': title,
  'details': 'The store needs one.',
  'kind': 'question',
  'state': state,
  'choices': [for (final (at, label) in choices) {'id': at, 'label': label, 'recommended': at == '1'}],
  'multiple': false,
  'session': session,
  'workspace': workspace,
  'created_ms': at,
  'updated_ms': at,
  'revision': revision,
  'references': <Object?>[],
  'thread': <Object?>[],
  'waiting': false,
  'delivery': 'nothing',
};

final class FakeAsks {
  final asks = <String, Map<String, Object?>>{};

  /// Whether the host has the asks service: without it there is no `asks/*` method.
  bool service = true;

  /// Every call any link made, as `(method, params)`.
  final calls = <(String, Map<String, Object?>)>[];
  final links = <FakeAsksLink>[];

  /// What `asks/continue` waits for before it answers, as the host waits for the agent.
  Future<void>? continued;

  /// Whether pushes wait for [flush] rather than going at once.
  bool holdPushes = false;
  final _held = <void Function()>[];
  int _clock = 2000;

  void add(Map<String, Object?> ask) => asks['${ask['id']}'] = ask;

  HostControl control() => HostControl.dialing(() async {
    final link = FakeAsksLink(this);
    links.add(link);
    return link;
  });

  AsksHost host() => ControlAsksHost(control());

  /// Changes an ask as the agent or the host would, and tells the windows.
  void change(String id, Map<String, Object?> members) {
    final ask = asks[id]!;
    asks[id] = {...ask, ...members, 'revision': (ask['revision'] as int) + 1, 'updated_ms': _clock++};
    _publish(id);
  }

  /// Tells the windows that pushes about asks were dropped on their way, as the host does when a link fell behind.
  void miss() {
    const line = '{"jsonrpc":"2.0","method":"asks/changed","params":{"missed":true}}';
    for (final link in links) {
      if (link.subscribed) link.say(line);
    }
  }

  void flush() {
    for (final push in _held.toList()) {
      push();
    }
    _held.clear();
  }

  void _publish(String id) {
    final ask = asks[id]!;
    final line = jsonEncode({
      'jsonrpc': '2.0',
      'method': 'asks/changed',
      'params': {'id': id, 'revision': ask['revision'], 'state': ask['state'], 'by': 'person'},
    });
    for (final link in links) {
      if (!link.subscribed) continue;
      void push() => link.say(line);
      if (holdPushes) {
        _held.add(push);
      } else {
        push();
      }
    }
  }

  Object? _answer(FakeAsksLink link, String method, Map<String, Object?> params) {
    calls.add((method, params));
    if (method == 'asks/watch' || method == 'notify/subscribe') {
      link.subscribed = true;
      return const <String, Object?>{};
    }
    if (!service) throw (-32601, 'this host has no such method');
    if (method == 'asks/list') {
      // A list counts the follow-ups of each ask and leaves their words to `asks/read`.
      final listed = [for (final ask in asks.values) {...ask, 'thread': <Object?>[], 'thread_count': (ask['thread'] as List).length}];
      return {'asks': listed, 'total': asks.length, 'counts': {'open': asks.values.where((a) => a['state'] == 'open').length}};
    }
    final id = '${params['id']}';
    final ask = asks[id] ?? (throw (-32003, 'there is no ask $id'));
    if (method == 'asks/read') return {'ask': ask};
    if (method != 'asks/continue' && params['revision'] != ask['revision']) {
      throw (-32002, 'the ask $id is at revision ${ask['revision']}, not ${params['revision']}');
    }
    final person = switch (method) {
      'asks/answer' => {
        'state': 'answered',
        'answer': {'at_ms': _clock, 'choices': params['choices'] ?? <Object?>[], 'text': params['text']},
        'waiting': true,
        'delivery': 'waiting',
      },
      'asks/reply' => {'thread': [...ask['thread'] as List, {'at_ms': _clock, 'by': 'person', 'text': params['text']}], 'waiting': true},
      'asks/later' => {'later_until_ms': params['until_ms']},
      'asks/dismiss' => {'state': 'dismissed'},
      'asks/reopen' => {'state': 'open', 'answer': null},
      'asks/send_again' => {'delivery': 'waiting'},
      'asks/continue' => {'state': 'delivered', 'delivery': 'given'},
      _ => throw (-32003, 'this service has no such method'),
    };
    change(id, person);
    return {'ask': asks[id]};
  }
}

final class FakeAsksLink implements HostLink {
  FakeAsksLink(this._host);

  final FakeAsks _host;
  bool subscribed = false;
  final _messages = StreamController<String>();

  @override
  Stream<String> get messages => _messages.stream;

  void say(String line) {
    if (!_messages.isClosed) _messages.add(line);
  }

  @override
  Future<void> send(String message) async {
    if (_messages.isClosed) throw LinkEnded();
    final request = jsonDecode(message) as Map<String, Object?>;
    final id = request['id'];
    if (request['method'] == 'asks/continue' && _host.continued != null) await _host.continued;
    try {
      final result = _host._answer(this, request['method'] as String, (request['params'] as Map).cast<String, Object?>());
      say(jsonEncode({'jsonrpc': '2.0', 'id': id, 'result': result}));
    } on (int, String) catch (refusal) {
      say(jsonEncode({'jsonrpc': '2.0', 'id': id, 'error': {'code': refusal.$1, 'message': refusal.$2}}));
    }
  }

  @override
  Future<void> close() async {
    subscribed = false;
    if (!_messages.isClosed) await _messages.close();
  }
}
