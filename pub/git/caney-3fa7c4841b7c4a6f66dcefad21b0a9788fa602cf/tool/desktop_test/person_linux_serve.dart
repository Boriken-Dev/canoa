// Stand-ins for logind, the desktop's screen saver and GNOME's compositor, for `check_linux.sh --only person`: on the session bus it is given
// (a private `dbus-run-session`, never the person's own), which the app is told is the system's bus as well. It takes commands on its input,
// one a line, and answers each with the line itself:
//
//   hint on|off    the session's LockedHint, by PropertiesChanged
//   saver on|off   the screen saver's ActiveChanged
//   sleep on|off   logind's PrepareForSleep
//   idle MS|none   GNOME's compositor is there and says so, or is not there
//   count          answers `count N`: how many programs are connected to the bus
//
// It prints `ready` once it owns the names.
//
//   dart run tool/desktop_test/person_linux_serve.dart
import 'dart:convert';
import 'dart:io';

import 'package:dbus/dbus.dart';

const _login = 'org.freedesktop.login1';
const _loginPath = '/org/freedesktop/login1';
const _saver = 'org.freedesktop.ScreenSaver';
const _mutter = 'org.gnome.Mutter.IdleMonitor';

Future<void> main() async {
  final address = Platform.environment['DBUS_SESSION_BUS_ADDRESS'] ?? '';
  if (address.isEmpty || address.startsWith('unix:path=/run/user/')) {
    stderr.writeln(
      'Run inside a private dbus-run-session, never the session bus of the person.',
    );
    exit(2);
  }
  final client = DBusClient.session();
  final session = _Session('$_loginPath/session/_31');
  final manager = _Answers(_loginPath, {
    'GetSession': () => DBusObjectPath(session.path.value),
  });
  var active = false;
  var idle = 0;
  final saver = _Answers('/org/freedesktop/ScreenSaver', {
    'GetActive': () => DBusBoolean(active),
  });
  for (final object in [
    session,
    _Session('$_loginPath/session/auto'),
    manager,
    saver,
    _Answers('/org/gnome/Mutter/IdleMonitor/Core', {
      'GetIdletime': () => DBusUint64(idle),
    }),
  ]) {
    await client.registerObject(object);
  }
  for (final name in [_login, _saver]) {
    if (await client.requestName(name) != DBusRequestNameReply.primaryOwner) {
      stderr.writeln('$name is owned already.');
      exit(1);
    }
  }
  stdout.writeln('ready');
  await for (final line
      in stdin.transform(utf8.decoder).transform(const LineSplitter())) {
    final words = line.trim().split(' ');
    final on = DBusBoolean(words.last == 'on');
    switch (words.first) {
      case 'hint':
        session.locked = on.value;
        await session.emitPropertiesChanged(
          '$_login.Session',
          changedProperties: {'LockedHint': on},
        );
      case 'saver':
        active = on.value;
        await saver.emitSignal(_saver, 'ActiveChanged', [on]);
      case 'sleep':
        await manager.emitSignal('$_login.Manager', 'PrepareForSleep', [on]);
      case 'idle' when words.last == 'none':
        await client.releaseName(_mutter);
      case 'idle':
        idle = int.parse(words.last);
        await client.requestName(_mutter);
      case 'count':
        final names = await client.listNames();
        stdout.writeln(
          'count ${names.where((name) => name.startsWith(':')).length}',
        );
        continue;
    }
    stdout.writeln(line);
  }
  await client.close();
  exit(0);
}

/// An object whose calls have no arguments that matter.
final class _Answers extends DBusObject {
  _Answers(String path, this.answers) : super(DBusObjectPath(path));

  final Map<String, DBusValue Function()> answers;

  @override
  Future<DBusMethodResponse> handleMethodCall(DBusMethodCall call) async =>
      switch (answers[call.name]) {
        final answer? => DBusMethodSuccessResponse([answer()]),
        null => DBusMethodErrorResponse.unknownMethod(),
      };
}

final class _Session extends DBusObject {
  _Session(String path) : super(DBusObjectPath(path));

  bool locked = false;

  @override
  Future<DBusMethodResponse> getProperty(String interface, String name) async =>
      switch (name) {
        'Id' => DBusGetPropertyResponse(const DBusString('1')),
        'LockedHint' => DBusGetPropertyResponse(DBusBoolean(locked)),
        _ => DBusMethodErrorResponse.unknownProperty(),
      };
}
