// The stand-in notification server of `notify_linux_server.dart` as a program, for `check_linux.sh`: it owns
// org.freedesktop.Notifications on the session bus it is given (a private `dbus-run-session`, never the person's own) and takes
// commands on its input, one a line:
//
//   invoke ID [TOKEN]   ActivationToken (when TOKEN is given), then ActionInvoked `default`, for the server's id ID
//
// It prints `ready` once it owns the name, `notify ID SUMMARY` for each Notify it answers and `close ID` for each CloseNotification.
//
//   dart run tool/desktop_test/notify_linux_serve.dart
import 'dart:async';
import 'dart:convert';
import 'dart:io';

import 'package:dbus/dbus.dart';

import 'notify_linux_server.dart';

Future<void> main() async {
  final address = Platform.environment['DBUS_SESSION_BUS_ADDRESS'] ?? '';
  if (address.isEmpty || address.startsWith('unix:path=/run/user/')) {
    stderr.writeln(
      'Run inside a private dbus-run-session, never the session bus of the person.',
    );
    exit(2);
  }
  final server = StandInNotificationsServer(client: DBusClient.session());
  await server.start();
  var calls = 0;
  var closed = 0;
  Timer.periodic(const Duration(milliseconds: 20), (_) {
    while (calls < server.calls.length) {
      final call = server.calls[calls++];
      stdout.writeln('notify ${call.returnedId} ${call.summary}');
    }
    while (closed < server.closedIds.length) {
      stdout.writeln('close ${server.closedIds[closed++]}');
    }
  });
  stdout.writeln('ready');
  await for (final line
      in stdin.transform(utf8.decoder).transform(const LineSplitter())) {
    final words = line.trim().split(' ');
    if (words.first == 'invoke' && words.length >= 2) {
      final id = int.parse(words[1]);
      if (words.length >= 3) await server.sendActivationToken(id, words[2]);
      await server.sendActionInvoked(id);
      stdout.writeln('invoked $id');
    }
  }
  await server.stop();
  exit(0);
}
