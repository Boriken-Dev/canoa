// An app that starts canoa as Canoa's desktop app does, prints its pid, and dies without stopping it, as a crash
// would. Plain Dart: `dart run test/fixtures/dying_parent.dart HOST CONFIG PEER_HOME`.
import 'dart:io';

import 'package:canoa/desktop/host_tool_io.dart';

Future<void> main(List<String> args) async {
  final tool = ProcessHostTool(args[0], environment: {'AGENTIC_PEER_HOME': args[2]});
  final child = await tool.start(['serve', '--config', args[1], '--until-stdin-closes']);
  child.errors.listen(stderr.writeln);
  final said = await child.lines.take(1).toList();
  if (said.isEmpty) {
    stderr.writeln('the host ended with status ${await child.exitCode} before it printed a line');
    exit(2);
  }
  stdout.writeln(child.pid);
  await stdout.flush();
  exit(0);
}
