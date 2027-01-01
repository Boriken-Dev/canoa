import 'package:caney_tui/caney_tui.dart';
import 'package:coqui_acp_chat/coqui_acp_chat.dart' show ChatSession;

import 'chat.dart';

/// Numbers stay with the same conversations until the list is reopened.
final class ConversationPicker {
  ConversationPicker(this.sessions, this.labels, {required this.plain}) {
    _menu();
  }

  final List<ChatSession> sessions;
  final List<String> labels;
  final bool plain;
  late Choice _choice;
  late NumberedList<int> _numbered;
  var _number = '';
  var _closing = false;
  var _headingDue = true;

  void _menu() {
    final rows = [
      ...labels,
      if (!_closing) tr('cmd_close'),
      if (plain) tr('foryou_back'),
    ];
    _choice = Choice(rows);
    _numbered = NumberedList([
      for (final (index, label) in rows.indexed) PickItem(index, label: label),
    ], again: tr('pick_again'));
    _headingDue = true;
  }

  /// Null means keep picking. A result without a session goes back.
  ({ChatSession? session, bool close})? press(Stroke stroke) {
    final int? index;
    if (plain) {
      index = _numbered.press(stroke)?.value;
    } else {
      if (stroke.pasted) return null;
      if (stroke.chord == null && RegExp(r'^\d+$').hasMatch(stroke.text)) {
        _number += stroke.text;
        _choice.selected = null;
        _choice.press(Stroke.typed(_number));
        return null;
      }
      _number = '';
      index = _choice.press(stroke);
    }
    if (index == null) return null;
    if (index < sessions.length) {
      return (session: sessions[index], close: _closing);
    }
    if (!_closing && index == sessions.length) {
      _closing = true;
      _menu();
      return null;
    }
    return (session: null, close: false);
  }

  void draw(List<Line> fixed, List<Line> live, TerminalSize size) {
    final title = tr(_closing ? 'cmd_close' : 'cmd_sessions');
    if (plain) {
      if (_headingDue) fixed.add([Span(title)]);
      _headingDue = false;
      fixed.addAll(_numbered.unwritten());
      return;
    }
    live.add([Span(oneRow(title, size.columns), Style.bold)]);
    final rows = (size.rows - 3).clamp(1, _choice.labels.length);
    final first = ((_choice.selected ?? 0) - rows ~/ 2).clamp(
      0,
      _choice.labels.length - rows,
    );
    for (final line in _choice.lines().skip(first).take(rows)) {
      live.add([
        Span(oneRow(line.single.text, size.columns), line.single.style),
      ]);
    }
  }
}
