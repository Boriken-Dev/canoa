/// The arguments of `canoa_tui`, read until the program: flags after it belong to that program.
final class TuiArgs {
  const TuiArgs({
    required this.plain,
    this.quiet = false,
    this.host,
    this.agent,
    required this.resume,
    this.resumeId,
    required this.program,
  });

  final bool plain;

  /// `--quiet`: no notice when a turn ends or a question comes while the window is not in front.
  final bool quiet;

  /// `--host`: the `link` program, instead of the one beside this executable or on `PATH`.
  final String? host;

  /// `--agent`: the host's entry, so the list is not shown.
  final String? agent;

  /// `--resume` was given.
  final bool resume;

  /// The session named after `--resume`, when one was.
  final String? resumeId;

  /// The program and its arguments. Empty means open the host.
  final List<String> program;

  bool get opensHost => program.isEmpty;

  static TuiArgs parse(List<String> args) {
    var plain = false;
    var quiet = false;
    String? host, agent, resumeId;
    var resume = false;
    final program = <String>[];
    for (var i = 0; i < args.length; i++) {
      if (program.isNotEmpty) {
        program.add(args[i]);
        continue;
      }
      switch (args[i]) {
        case '--plain':
          plain = true;
          break;
        case '--quiet':
          quiet = true;
          break;
        case '--host':
          host = _value(args, ++i, '--host');
          break;
        case '--agent':
          agent = _value(args, ++i, '--agent');
          break;
        case '--resume':
          resume = true;
          if (i + 1 < args.length && !args[i + 1].startsWith('-')) {
            resumeId = args[++i];
          }
          break;
        default:
          if (args[i].startsWith('-'))
            throw FormatException('${args[i]} is not an option');
          program.add(args[i]);
      }
    }
    return TuiArgs(
      plain: plain,
      quiet: quiet,
      host: host,
      agent: agent,
      resume: resume,
      resumeId: resumeId,
      program: program,
    );
  }

  static String _value(List<String> args, int index, String flag) {
    if (index >= args.length || args[index].startsWith('-')) {
      throw FormatException('$flag needs a value');
    }
    return args[index];
  }
}
