// What the delegation tests share: the host's events as the app receives them, and an agent in memory that answers the app's own
// requests to the host the way the host does.
import 'dart:async';
import 'dart:convert';

import 'package:canoa/acp/client.dart';
import 'package:canoa/acp/delegate.dart';
import 'package:canoa/session_store.dart';


Map<String, Object?> taskNotice(String task, Map<String, Object?> event) => {
  'jsonrpc': '2.0',
  'method': delegateEventMethod,
  'params': {'sessionId': 's1', 'taskId': task, 'event': event},
};

Map<String, Object?> taskEvent(
  String id,
  String state, {
  String title = 'Fix the tests',
  String source = 'codex',
  String? at,
  bool remote = false,
  Map<String, Object?>? usage,
}) => {
  'task': {
    'id': id,
    'status': {'state': 'TASK_STATE_$state', 'timestamp': ?at},
    'metadata': {'title': title, 'source': source, 'folder': '/work', if (remote) 'remote': true, 'usage': ?usage},
  },
};

Map<String, Object?> statusEvent(String state, {String? at, String? note}) => {
  'statusUpdate': {
    'status': {
      'state': 'TASK_STATE_$state',
      'timestamp': ?at,
      if (note != null)
        'message': {
          'parts': [
            {'text': note},
          ],
        },
    },
  },
};

const permissionOptions = [
  {'optionId': 'allow-once', 'name': 'Yes', 'kind': 'allow_once'},
  {'optionId': 'allow-always', 'name': 'Yes, for the session', 'kind': 'allow_always'},
  {'optionId': 'reject', 'name': 'No', 'kind': 'reject_once'},
];

/// An agent in memory, speaking v1, that answers the app's own requests to the host the way the host does.
final class DelegateHost {
  final incoming = StreamController<String>();
  final sent = <Map<String, dynamic>>[];
  late VerifiedAgent client;

  /// What the host answers a `history` request with, by task.
  final histories = <String, List<Object?>>{};

  /// What the host answers a `targets` request with, and what it does with a `start`: an error message, or null to make the task;
  /// [silent] leaves a start unanswered.
  Map<String, Object?> targets = {'targets': <Object?>[]};
  String? refuseStart;

  /// What the host answers a `context` request with, by kind; a kind with none is answered with an error.
  final contexts = <String, Map<String, Object?>>{};
  bool silent = false;
  final started = <String, String>{};

  Future<ChatSession> start(SessionStore store, {String label = 'Scripted', bool decide = true}) async {
    client = VerifiedAgent.fromChild(
      label: label,
      messages: incoming.stream,
      decider: decide ? store.askPermission : null,
      close: () async {},
      send: (line) async {
        final message = jsonDecode(line) as Map<String, dynamic>;
        sent.add(message);
        final id = message['id'];
        switch (message['method']) {
          case 'initialize':
            reply(id, {'protocolVersion': 1, 'agentCapabilities': <String, Object?>{}});
          case 'session/new':
            reply(id, {'sessionId': 's1'});
          case delegateStopMethod:
            reply(id, <String, Object?>{});
          case delegateTargetsMethod:
            final only = message['params']['source'];
            reply(id, {
              ...targets,
              'targets': [
                for (final target in (targets['targets'] as List).cast<Map<String, Object?>>())
                  if (only == null || target['source'] == only) target,
              ],
            });
          case delegateStartMethod:
            final params = message['params'] as Map<String, dynamic>;
            if (silent) break;
            if (refuseStart != null) {
              incoming.add(jsonEncode({'jsonrpc': '2.0', 'id': id, 'error': {'code': -32602, 'message': refuseStart}}));
              break;
            }
            final key = params['requestId'] as String;
            final repeated = started.containsKey(key);
            final task = started.putIfAbsent(key, () => 'task-${started.length + 1}');
            reply(id, {'taskId': task, 'state': 'working', if (repeated) 'repeated': true});
          case delegateContextMethod:
            final held = contexts[message['params']['kind']];
            if (held == null) {
              incoming.add(jsonEncode({'jsonrpc': '2.0', 'id': id, 'error': {'code': -32602, 'message': 'this conversation has no turns to hand over yet'}}));
            } else {
              reply(id, held);
            }
          case delegateHistoryMethod:
            reply(id, {'updates': histories[message['params']['taskId']] ?? const []});
          case 'session/prompt' || 'session/cancel' || null:
            break;
          default:
            if (id != null) reply(id, <String, Object?>{});
        }
      },
    );
    await client.initialize();
    final opened = await client.openSession(cwd: '/work');
    final session = store.addProviderSession(title: label, agent: label, peerId: client.peerId, remoteSessionId: opened.id, cwd: '/work');
    store.attachVerifiedClient(session.id, client);
    store.select(session.id);
    return session;
  }

  void reply(Object? id, Object? result) => incoming.add(jsonEncode({'jsonrpc': '2.0', 'id': id, 'result': result}));

  void say(Map<String, Object?> message) => incoming.add(jsonEncode(message));

  /// A report of a built-in subagent, so a later question that names [id] is that child's.
  void nameChild(String id, {String? title}) {
    say({
      'jsonrpc': '2.0',
      'method': 'session/update',
      'params': {
        'sessionId': 's1',
        'update': {
          'sessionUpdate': 'tool_call_update',
          'toolCallId': id,
          '_meta': {
            'dev.boriken.coqui.acp/child': {
              'id': id,
              'parentToolCallId': id,
              if (title != null) 'title': title,
              'state': 'working',
            },
          },
        },
      },
    });
  }

  /// A permission request of the conversation's own agent (`parent`), or of the task [task] (the host's `TASK:CALL`).
  /// [version] 2 puts the call under `subject`, as that version of the protocol does. [prefixed] false leaves the call id
  /// without the task's id, so the task is found only from `_meta`. [child] names a built-in subagent as the one that asks.
  void ask(
    int id,
    String title, {
    String? task,
    String call = 'c',
    Object? input = const {'file_path': 'a.txt'},
    int version = 1,
    bool prefixed = true,
    String? child,
  }) {
    final callId = task == null
        ? 'p$id'
        : prefixed
        ? '$task:$call$id'
        : '$call$id';
    final tool = {'toolCallId': callId, 'title': title, 'kind': 'edit', 'rawInput': input};
    say({
      'jsonrpc': '2.0',
      'id': id,
      'method': 'session/request_permission',
      'params': {
        'sessionId': 's1',
        if (version == 1) 'toolCall': tool,
        if (version != 1) 'subject': {'type': 'tool_call', 'toolCall': tool},
        'options': permissionOptions,
        if (task != null || child != null)
          '_meta': {
            if (task != null) delegateMeta: {'taskId': task, 'title': 'Fix the tests', 'source': 'codex'},
            if (child != null) 'dev.boriken.coqui.acp/child': {'id': child},
          },
      },
    });
  }

  Map<String, dynamic>? answerTo(int id) => sent.where((message) => message['id'] == id && message['method'] == null).firstOrNull;

  List<Map<String, dynamic>> sentOf(String method) => [for (final message in sent) if (message['method'] == method) message];
}
