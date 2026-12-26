import 'dart:convert';
import 'package:canoa_client/control/host_link.dart';

import '../brand.dart';
import 'host_tool_stub.dart' if (dart.library.io) 'host_tool_io.dart' as platform;

export 'package:canoa_client/control/host_link.dart';
export 'package:canoa_client/control/host_listening.dart';

/// The status of `canoa serve` when another host holds its home.
const int statusHeld = 3;

/// A key in the host's trust store: paired, or waiting for a person to accept it.
final class HostKey {
  const HostKey({required this.id, required this.accepted, this.from, this.own = false});

  final String id;
  final bool accepted;

  /// Whether the person marked it as one of their own devices (their browser, their phone): the host serves it as this app is
  /// served, every method and the person's own records.
  final bool own;

  /// Where a waiting key connected from, when the host recorded it.
  final String? from;

  /// The lines of `peers --format json`. A line that is not one key is left out.
  static List<HostKey> parseAll(String text) => [
    for (final line in const LineSplitter().convert(text))
      if (_parse(line) case final HostKey key) key,
  ];

  static HostKey? _parse(String line) {
    try {
      final value = jsonDecode(line);
      if (value is! Map || value['peer'] is! String) return null;
      final state = value['state'];
      if (state != 'accepted' && state != 'waiting') return null;
      return HostKey(
        id: value['peer'] as String,
        accepted: state == 'accepted',
        from: value['source'] is String ? value['source'] as String : null,
        own: value['own'] == true,
      );
    } on FormatException {
      return null;
    }
  }
}

/// What one `canoa` command left when it ended.
final class HostOutput {
  const HostOutput(this.exitCode, this.stdout, this.stderr);
  final int exitCode;
  final String stdout;
  final String stderr;
}

/// A `canoa` command running: in this app's own process through the library, or as a child where `CANOA_HOST` names one.
abstract interface class HostChild {
  /// The process it runs in.
  int get pid;

  /// Its standard output, line by line.
  Stream<String> get lines;

  /// Its standard error, line by line.
  Stream<String> get errors;
  Future<int> get exitCode;

  /// Closes its input, which `serve --until-stdin-closes` ends on, with every agent it started.
  Future<void> closeInput();

  /// Ends it at once.
  void kill();
}

/// A [HostChild] that is a `serve` in this process, which can be connected to without a socket.
abstract interface class HostLinks {
  /// Throws when the host does not serve [entry] (yet), or has stopped.
  HostLink openLink(String entry);
}

/// How this app runs `canoa` commands.
abstract interface class HostTool {
  /// What they run from: the library's file, or the program's.
  String get path;
  Future<HostChild> start(List<String> args);
  Future<HostOutput> run(List<String> args);
}

/// How to run `canoa`: the program `CANOA_HOST` names, for tests, else the library this app carries, else not at all. A
/// web build has none.
HostTool? findHostTool() => platform.findHostTool();

/// What the browser extension's Start button runs for [tool]: this app, when the host is the library it carries; null otherwise.
String? browserLaunch(HostTool? tool) => platform.browserLaunch(tool);

/// A port on loopback that nothing listens on at this moment.
Future<int> freeLoopbackPort() => platform.freeLoopbackPort();

/// What a line of a host's standard error says after its `canoa: ` prefix (a host built before the rename wrote
/// `canoa-host: `), or null for any other line.
String? hostSaid(String line) {
  for (final prefix in const ['${Brand.program}: ', '${Brand.program}-host: ']) {
    if (line.startsWith(prefix)) return line.substring(prefix.length);
  }
  return null;
}
