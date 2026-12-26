import 'package:canoa_client/control/host_control.dart';
import 'package:canoa_client/control/host_link.dart';

import 'host_supervisor.dart';

export 'package:canoa_client/control/host_control.dart';

/// The control channel of the host this app runs in its own process. A request gives up when the host is not up within [wait].
HostControl supervisedHostControl(HostSupervisor host, {Duration wait = const Duration(seconds: 20)}) {
  final within = wait;
  return HostControl(wait: within, ({required bool wait, required bool Function() closed}) => _whenUp(host, wait, closed, within));
}

Future<HostLink> _whenUp(HostSupervisor host, bool wait, bool Function() closed, Duration within) async {
  if (!wait && host.phase != HostPhase.running && host.phase != HostPhase.idle) {
    throw StateError(host.problem ?? 'the host is not running');
  }
  final deadline = DateTime.now().add(within);
  while (host.phase != HostPhase.running && host.phase != HostPhase.idle) {
    if (closed()) throw StateError('the host is closed');
    if (DateTime.now().isAfter(deadline) || host.phase == HostPhase.failed || host.phase == HostPhase.held) {
      throw StateError(host.problem ?? 'the host is not running');
    }
    await Future<void>.delayed(const Duration(milliseconds: 25));
  }
  if (closed()) throw StateError('the host is closed');
  return host.openLink('@control');
}
