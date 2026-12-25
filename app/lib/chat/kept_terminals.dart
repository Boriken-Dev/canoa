import 'package:coqui_acp_chat/coqui_acp_chat.dart' show TerminalView;

/// Hands a transcript the same map of a conversation's terminals for as long as nothing in them changed.
///
/// The session gives a new view of its terminals each time it is read, and a terminal prints into its [TerminalView] in place, so
/// neither tells the transcript when to draw its commands' cards again. The transcript tells what is below it only when the map it
/// is given is another object, so [of] gives another one when a terminal joined, left, printed or ended, and the one it gave before
/// otherwise.
final class KeptTerminals {
  Map<String, TerminalView> _kept = const {};
  List<_Seen> _seen = const [];

  /// [live], as the same map as last time unless a terminal of it joined, left, printed or ended since.
  Map<String, TerminalView> of(Map<String, TerminalView> live) {
    if (live.isEmpty && _seen.isEmpty) return _kept;
    final now = [for (final MapEntry(:key, :value) in live.entries) _Seen(key, value)];
    if (_same(now)) return _kept;
    _seen = now;
    return _kept = Map.unmodifiable(Map.of(live));
  }

  bool _same(List<_Seen> now) {
    if (now.length != _seen.length) return false;
    for (var i = 0; i < now.length; i++) {
      if (!now[i].matches(_seen[i])) return false;
    }
    return true;
  }
}

/// What one terminal was when it was last looked at: its view, the very text it had printed, its command and whether it ended.
final class _Seen {
  _Seen(this.id, this.view) : output = view.output, command = view.command, exitCode = view.exitCode;

  final String id;
  final TerminalView view;
  final String output;
  final String? command;
  final int? exitCode;

  /// The view keeps the one string of its output until it prints again, so the same string is the same output.
  bool matches(_Seen other) =>
      id == other.id && identical(view, other.view) && identical(output, other.output) && command == other.command && exitCode == other.exitCode;
}
