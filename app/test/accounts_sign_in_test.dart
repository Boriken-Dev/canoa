// A sign-in follows the host's run. The link that started it can end; the next one reads the same run and does not start another.
import 'dart:async';
import 'dart:convert';

import 'package:canoa/accounts/accounts_host.dart';
import 'package:canoa/desktop/host_control.dart';
import 'package:canoa/desktop/host_tool.dart';
import 'package:coqui_acp_chat/accounts.dart';
import 'package:flutter_test/flutter_test.dart';

/// A link that keeps what it was sent and answers what the test tells it to.
final class _Script implements HostLink {
  final sent = <Map<String, Object?>>[];
  final _out = StreamController<String>();
  void Function(_Script link, Map<String, Object?> message)? onMessage;

  @override
  Stream<String> get messages => _out.stream;

  @override
  Future<void> send(String message) async {
    final decoded = jsonDecode(message);
    if (decoded is! Map) return;
    final cast = decoded.cast<String, Object?>();
    sent.add(cast);
    onMessage?.call(this, cast);
  }

  void reply(Object? id, Object? result) {
    if (_out.isClosed) return;
    _out.add(jsonEncode({'jsonrpc': '2.0', 'id': id, 'result': result}));
  }

  void push(String method, Map<String, Object?> params) {
    if (_out.isClosed) return;
    _out.add(jsonEncode({'jsonrpc': '2.0', 'method': method, 'params': params}));
  }

  @override
  Future<void> close() async {
    if (!_out.isClosed) await _out.close();
  }
}

Map<String, Object?> _row({required int revision, String state = 'running'}) => {
  'id': 'sign-in-1',
  'revision': revision,
  'provider': 'claude_accounts',
  'name': 'metered',
  'method': 'api-key',
  'again': false,
  'state': state,
  'lines': ['Open the page'],
  'page': {'url': 'https://example.test/device', 'ends': 1893456000000},
  'question': {
    'title': 'Code',
    'schema': {
      'type': 'object',
      'properties': {'user': {'type': 'string'}},
    },
  },
  if (state == 'done') 'outcome': {'account': {'name': 'metered'}},
};

void main() {
  test('begin over a link that drops mid-way ends signed in, with one start sent', () async {
    final links = <_Script>[];
    final settled = Completer<void>();
    final control = HostControl.dialing(() async {
      final link = _Script();
      links.add(link);
      link.onMessage = (link, message) {
        final method = message['method'];
        final params = message['params'] is Map ? (message['params'] as Map).cast<String, Object?>() : const <String, Object?>{};
        final watch = params['watch'] == true;
        if (method == 'accounts/sign_ins' && !watch) {
          link.reply(message['id'], {'sign_ins': <Object?>[]});
        } else if (method == 'accounts/add' || method == 'accounts/login') {
          link.reply(message['id'], _row(revision: 1));
        } else if (method == 'accounts/sign_ins' && watch) {
          link.reply(message['id'], {'sign_ins': [_row(revision: 1)], 'watching': true});
          if (identical(link, links.first)) {
            Future<void>.delayed(const Duration(milliseconds: 40), link.close);
          } else {
            Future<void>.delayed(const Duration(milliseconds: 40), () {
              link.push('accounts/sign_in', {'sign_in': _row(revision: 2, state: 'done')});
              Future<void>.delayed(const Duration(milliseconds: 40), () {
                unawaited(link.close().whenComplete(() {
                  if (!settled.isCompleted) settled.complete();
                }));
              });
            });
          }
        }
      };
      return link;
    });
    final host = ControlAccountsHost(control);
    final run = host.begin(provider: 'claude_accounts', name: 'metered', method: 'api-key');
    var asked = 0;
    Object? last;
    run.addListener(() {
      if (run.asking != null && !identical(run.asking, last)) asked++;
      last = run.asking;
    });
    await settled.future.timeout(const Duration(seconds: 5));
    await Future<void>.delayed(const Duration(milliseconds: 20));
    expect(run.phase, SignInPhase.done);
    expect(run.account, 'metered');
    expect(run.said, ['Open the page']);
    expect(run.page, isNotNull);
    expect(asked, greaterThanOrEqualTo(2), reason: 'the question is shown again on the link that comes back');
    final starts = [for (final link in links) for (final message in link.sent) if (message['method'] == 'accounts/add' || message['method'] == 'accounts/login') message];
    expect(starts, hasLength(1));
    expect(links, hasLength(2));
    await control.close();
  });
}
