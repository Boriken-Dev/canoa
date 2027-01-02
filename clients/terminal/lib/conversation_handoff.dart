import 'dart:convert';
import 'dart:io';

import 'package:canoa_client/control/control_client.dart';
import 'package:canoa_client/control/program_link.dart';
import 'package:canoa_client/ledger/host_conversation.dart';

/// The available ways to open this conversation while the terminal holds it.
final class ConversationHandoff {
  ConversationHandoff({
    required this.desktopProblem,
    required this.web,
    this.shared = true,
    this.phone = const [],
    required this.startDesktop,
    required this.startBrowser,
  });

  final String? desktopProblem;
  final Uri? web;
  final bool shared;
  final List<Uri> phone;
  final Future<void> Function() startDesktop;
  final Future<void> Function(Uri) startBrowser;

  static Future<ConversationHandoff> load(
    HostConversation conversation, {
    required ProgramLink link,
    required ControlClient control,
    bool shared = false,
    required Future<String?> Function() locate,
    required Future<void> Function(String key) desktop,
    required Future<void> Function(Uri url) browser,
  }) async {
    final (desktopProblem, hello, notifications, running) = await (
      locate(),
      _hello(link),
      _notifications(control),
      shared ? Future.value(true) : _running(control, conversation),
    ).wait;
    final web = hello is Map ? hello['web_app'] : null;
    final local = conversation.at(web is Map ? web['url'] : null);
    final phone = phonePages(notifications, conversation)..remove(local);
    return ConversationHandoff(
      desktopProblem: desktopProblem,
      web: local,
      shared: running,
      phone: phone.toList(),
      startDesktop: () => desktop(conversation.key),
      startBrowser: browser,
    );
  }

  /// The same page setting used for an ask notice on a phone.
  static Set<Uri> phonePages(Object? notifications, HostConversation target) {
    if (notifications is! Map ||
        notifications['value'] is! Map ||
        notifications['value']['notifiers'] is! Map) {
      return {};
    }
    final section = notifications['value'] as Map;
    final notifiers = section['notifiers'] as Map;
    final routes = section['ask'];
    return {
      for (final notifier
          in (routes is List
              ? routes.map((name) => notifiers[name])
              : notifiers.values))
        if (notifier is Map &&
            notifier['provider'] == 'ntfy' &&
            notifier['settings'] is Map)
          ?target.at(notifier['settings']['page']),
    };
  }

  static Future<Object?> _hello(ProgramLink link) async {
    try {
      final stream = await link.open('@hello', another: true);
      try {
        return jsonDecode(
          await stream.messages.first.timeout(const Duration(seconds: 3)),
        );
      } finally {
        await stream.close();
      }
    } on Object {
      return null;
    }
  }

  static Future<Object?> _notifications(ControlClient control) async {
    try {
      return await control.call('config/get', {'section': 'notifications'});
    } on ControlFailed {
      return null;
    }
  }

  static Future<bool> _running(
    ControlClient control,
    HostConversation target,
  ) async {
    final answer = await control.call('sessions/running');
    return answer is Map &&
        answer['sessions'] is List &&
        (answer['sessions'] as List).any(
          (row) =>
              row is Map &&
              row['entry'] == target.entry &&
              row['session'] == target.session,
        );
  }
}

Future<void> openHandoffBrowser(Uri url) async {
  final (program, arguments) = Platform.isWindows
      ? ('rundll32.exe', ['url.dll,FileProtocolHandler', '$url'])
      : (Platform.isMacOS ? 'open' : 'xdg-open', ['$url']);
  final result = await Process.run(program, arguments);
  if (result.exitCode != 0) {
    throw StateError(result.stderr.toString().trim());
  }
}
