import 'dart:async';

import 'package:dbus/dbus.dart';

/// Stand-in `org.freedesktop.Notifications` server over a private D-Bus session bus for tests.
final class StandInNotificationsServer {
  StandInNotificationsServer({
    required this.client,
    this.capabilities = const ['actions', 'body', 'body-markup'],
    this.reuseReplacedId = true,
  }) {
    _object = _NotificationsObject(this);
  }

  static const busName = 'org.freedesktop.Notifications';
  static const objectPath = '/org/freedesktop/Notifications';
  static const interfaceName = 'org.freedesktop.Notifications';

  final DBusClient client;
  final List<String> capabilities;
  final bool reuseReplacedId;

  late final _NotificationsObject _object;
  final calls = <RecordedCall>[];
  final closedIds = <int>[];
  int nextId = 1;
  Completer<void>? holdNextNotify;
  Completer<void>? holdNextCapabilities;
  bool failNextNotify = false;

  Future<void> start() async {
    await client.registerObject(_object);
    final reply = await client.requestName(busName);
    if (reply != DBusRequestNameReply.primaryOwner &&
        reply != DBusRequestNameReply.alreadyOwner) {
      throw StateError('Failed to own $busName: $reply');
    }
  }

  Future<void> sendActivationToken(int id, String token) => _object.emitSignal(
    interfaceName,
    'ActivationToken',
    [DBusUint32(id), DBusString(token)],
  );

  Future<void> sendActionInvoked(int id, [String actionKey = 'default']) =>
      _object.emitSignal(interfaceName, 'ActionInvoked', [
        DBusUint32(id),
        DBusString(actionKey),
      ]);

  Future<void> sendNotificationClosed(int id, [int reason = 2]) =>
      _object.emitSignal(interfaceName, 'NotificationClosed', [
        DBusUint32(id),
        DBusUint32(reason),
      ]);

  Future<void> stop() => client.close();
}

final class RecordedCall {
  const RecordedCall({
    required this.appName,
    required this.replacesId,
    required this.appIcon,
    required this.summary,
    required this.body,
    required this.actions,
    required this.hints,
    required this.expireTimeout,
    required this.returnedId,
  });

  final String appName;
  final int replacesId;
  final String appIcon;
  final String summary;
  final String body;
  final List<String> actions;
  final Map<String, Object?> hints;
  final int expireTimeout;
  final int returnedId;
}

final class _NotificationsObject extends DBusObject {
  _NotificationsObject(this.server)
    : super(DBusObjectPath(StandInNotificationsServer.objectPath));

  final StandInNotificationsServer server;

  @override
  Future<DBusMethodResponse> handleMethodCall(DBusMethodCall methodCall) async {
    if (methodCall.interface != StandInNotificationsServer.interfaceName) {
      return DBusMethodErrorResponse.unknownInterface();
    }
    switch (methodCall.name) {
      case 'GetCapabilities':
        if (server.holdNextCapabilities case final hold?) {
          server.holdNextCapabilities = null;
          await hold.future;
        }
        return DBusMethodSuccessResponse([
          DBusArray.string(server.capabilities),
        ]);
      case 'GetServerInformation':
        return DBusMethodSuccessResponse(const [
          DBusString('caney-test'),
          DBusString('caney'),
          DBusString('1.0'),
          DBusString('1.2'),
        ]);
      case 'Notify':
        if (server.holdNextNotify case final hold?) {
          server.holdNextNotify = null;
          await hold.future;
        }
        if (server.failNextNotify) {
          server.failNextNotify = false;
          return DBusMethodErrorResponse.failed('Injected Notify failure.');
        }
        if (methodCall.values.length != 8) {
          return DBusMethodErrorResponse.invalidArgs();
        }
        final appName = methodCall.values[0].asString();
        final replacesId = methodCall.values[1].asUint32();
        final appIcon = methodCall.values[2].asString();
        final summary = methodCall.values[3].asString();
        final body = methodCall.values[4].asString();
        final actions = methodCall.values[5].asStringArray().toList();
        final hints = methodCall.values[6].asStringVariantDict().map(
          (key, value) => MapEntry(key, value.toNative()),
        );
        final expireTimeout = methodCall.values[7].asInt32();
        final id = (replacesId != 0 && server.reuseReplacedId)
            ? replacesId
            : server.nextId++;
        server.calls.add(
          RecordedCall(
            appName: appName,
            replacesId: replacesId,
            appIcon: appIcon,
            summary: summary,
            body: body,
            actions: actions,
            hints: hints,
            expireTimeout: expireTimeout,
            returnedId: id,
          ),
        );
        return DBusMethodSuccessResponse([DBusUint32(id)]);
      case 'CloseNotification':
        if (methodCall.values.length != 1) {
          return DBusMethodErrorResponse.invalidArgs();
        }
        final id = methodCall.values[0].asUint32();
        server.closedIds.add(id);
        await server.sendNotificationClosed(id, 3);
        return DBusMethodSuccessResponse();
      default:
        return DBusMethodErrorResponse.unknownMethod();
    }
  }
}
