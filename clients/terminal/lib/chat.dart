import 'dart:async';
import 'dart:io';

import 'package:canoa_client/brand.dart';
import 'package:canoa_client/l10n/base_text.dart';
import 'package:caney_core/caney_core.dart' show AppWords;
import 'package:caney_core/diff.dart';
import 'package:caney_tui/caney_tui.dart';
import 'package:coqui_acp/coqui_acp.dart';
import 'package:coqui_acp_chat/coqui_acp_chat.dart' hide Choice;

// The chat model folds controls in short descriptions into spaces, so they are spelled out before it. A line break becomes this
// private character, which the text cannot hold itself: `disclose` spells that one out too.
const _break = '\ue00a';
String _lines(String text) =>
    text.replaceAll('\r\n', '\n').split('\n').map(disclose).join(_break);

/// The lines of a question's text, each behind a bar, so that none can pass for one of ours.
Iterable<Line> _barred(String text) => text
    .split(RegExp('[\n$_break]'))
    .map((line) => [Span('│ ${disclose(line)}')]);

/// How many unchanged lines stay beside a change, and how many lines a question shows.
const _around = 3;
const _mostLines = 40;

/// The change an edit would make: removed and added lines, with a few lines around them.
Iterable<Line> _changeLines(ToolChange change) sync* {
  switch (change) {
    case ToolDiff(:final path, :final oldText, :final newText):
      if (path.isNotEmpty) yield* _barred(path);
      yield* _diffLines(compareTexts(oldText ?? '', newText));
    case ToolPatch(:final text, :final paths):
      for (final path in paths) {
        if (path.isNotEmpty) yield* _barred(path);
      }
      if (text.isNotEmpty) yield* _diffLines(readDiff(text));
  }
}

Iterable<Line> _diffLines(TextDiff diff) sync* {
  if (diff.limit == DiffLimit.tooLarge) {
    yield [Span(tr('too_long'))];
    return;
  }
  final lines = [
    for (final line in diff.lines)
      if (line.kind == DiffKind.kept || line.kind == DiffKind.added || line.kind == DiffKind.removed) line,
  ];
  final show = List<bool>.filled(lines.length, false);
  for (var i = 0; i < lines.length; i++) {
    if (lines[i].kind == DiffKind.kept) continue;
    final from = i < _around ? 0 : i - _around;
    final last = lines.length - 1;
    final to = i + _around > last ? last : i + _around;
    for (var j = from; j <= to; j++) {
      show[j] = true;
    }
  }
  var shown = 0;
  var hidden = 0;
  for (var i = 0; i < lines.length; i++) {
    if (!show[i] || shown >= _mostLines) {
      hidden++;
      continue;
    }
    final mark = switch (lines[i].kind) {
      DiffKind.added => '+ ',
      DiffKind.removed => '- ',
      _ => '  ',
    };
    yield* _barred('$mark${lines[i].text}');
    shown++;
  }
  if (diff.limit == DiffLimit.rough || diff.limit == DiffLimit.cut) {
    yield [Span(tr('too_long'))];
  }
  if (hidden > 0) yield [Span(tr('more_lines', {'count': hidden}))];
}

AcpPermissionRequest visibleRequest(AcpPermissionRequest q) =>
    AcpPermissionRequest(
      sessionId: q.sessionId,
      toolCallId: q.toolCallId,
      kind: q.kind,
      title: q.title == null ? null : disclose(q.title!),
      description: q.description == null ? null : _lines(q.description!),
      rawInput: switch (q.rawInput) {
        Map input => {
          for (final MapEntry(:key, :value) in input.entries)
            if (key is String)
              disclose(key): value is String ? _lines(value) : value,
        },
        _ => q.rawInput,
      },
      toolCall: q.toolCall,
      options: q.options,
    );

/// The keys the hints name. [Choice] and [InputLine] read the stroke themselves.
final keyTable = KeyTable(const [
  KeySpec(id: 'enter', what: 'Send or confirm', keys: 'Enter'),
  KeySpec(id: 'newline', what: 'Insert a line break', keys: 'Alt+Enter'),
  KeySpec(
    id: 'shift_newline',
    what: 'Insert a line break',
    keys: 'Shift+Enter',
  ),
  KeySpec(id: 'stop_turn_esc', what: 'Stop the turn', keys: 'Esc'),
  KeySpec(id: 'interrupt', what: 'Stop, clear or exit', keys: 'Ctrl+C'),
  KeySpec(id: 'exit', what: 'Exit with an empty message', keys: 'Ctrl+D'),
  KeySpec(
    id: 'recall_prompt',
    what: 'Recall a message or select an option',
    keys: 'Up',
  ),
  KeySpec(id: 'next_prompt', what: 'Next message or option', keys: 'Down'),
  KeySpec(id: 'left', what: 'Move left', keys: 'Left'),
  KeySpec(id: 'right', what: 'Move right', keys: 'Right'),
  KeySpec(id: 'home', what: 'Start of message', keys: 'Home'),
  KeySpec(id: 'end', what: 'End of message', keys: 'End'),
  KeySpec(id: 'word_left', what: 'Previous word', keys: 'Ctrl+Left'),
  KeySpec(id: 'word_right', what: 'Next word', keys: 'Ctrl+Right'),
  KeySpec(id: 'erase', what: 'Erase the previous character', keys: 'Backspace'),
  KeySpec(id: 'delete', what: 'Erase the next character', keys: 'Delete'),
]);

/// `en`, or `es` when this program's locale is Spanish.
String terminalLanguage() => Platform.localeName.toLowerCase().startsWith('es') ? 'es' : 'en';

/// The sentence [key] names (`ready`, or `terminal.ready`), with this build's names and the keys filled in.
String tr(String key, [Map<String, Object?> args = const {}]) {
  final full = key.contains('.') ? key : 'terminal.$key';
  final text = AppWords(terminalLanguage(), app: canoaWords, brand: canoaBrand)(full, args);
  return text.replaceAllMapped(RegExp(r'\{(\w+)\}'), (match) {
    final keys = keyTable.keys(match[1]!);
    return keys.isEmpty ? match[0]! : keys;
  });
}

final _inline = RegExp(
  r'\x60([^\x60]+)\x60|\*\*(.+?)\*\*|__(.+?)__|\*([^*]+)\*|_([^_]+)_',
);
Iterable<Line> markdown(String text) sync* {
  var fenced = false;
  for (var line in clean(text).split('\n')) {
    if (line.startsWith('\x60\x60\x60')) {
      fenced = !fenced;
      continue;
    }
    if (fenced || line.startsWith('    ')) {
      yield [Span(line, Style.code)];
      continue;
    }
    final heading = RegExp(r'^#{1,6} +').firstMatch(line);
    final base = heading == null ? Style.normal : Style.bold;
    line = line
        .substring(heading?.end ?? 0)
        .replaceFirst(RegExp(r'^[-*+] '), '• ');
    final spans = <Span>[];
    var offset = 0;
    for (final match in _inline.allMatches(line)) {
      spans.add(Span(line.substring(offset, match.start), base));
      final content = match.groups([1, 2, 3, 4, 5]).nonNulls.first;
      spans.add(
        Span(
          content,
          match[1] != null
              ? Style.code
              : match[2] != null || match[3] != null
              ? Style.bold
              : Style.italic,
        ),
      );
      offset = match.end;
    }
    yield [...spans, Span(line.substring(offset), base)];
  }
}

const _tool = {
  ToolStatus.pending: '○',
  ToolStatus.running: '…',
  ToolStatus.done: '✓',
  ToolStatus.failed: '×',
  ToolStatus.cancelled: '–',
  ToolStatus.stopped: '■',
};
const _plan = {
  PlanStatus.pending: '○',
  PlanStatus.running: '›',
  PlanStatus.done: '✓',
  PlanStatus.cancelled: '–',
};

String _optionName(AcpPermissionOption option) => switch (option.kind) {
  'allow_once' ||
  'allow_always' ||
  'reject_once' ||
  'reject_always' => tr(option.kind),
  _ => disclose(option.name),
};

class Conversation {
  Conversation(this.session);
  final ChatSession session;

  /// The screen's size for this frame. The program sets it before [render].
  TerminalSize size = (columns: 80, rows: 24);
  final input = InputLine(prompt: '› ');
  PermissionQuestion? _question;
  Choice _choice = Choice(const []);
  bool _fits = false;
  final _quiet = Stopwatch();
  ChatMessage? _stream;
  int _committed = 0;
  ChatMessage? _last;
  ChatTurn? _ended;

  /// The turn that was asked to stop, and since when: an agent that does not stop must not keep the person here.
  ChatTurn? _stopping;
  final _asked = Stopwatch();
  void Function(Iterable<Line> finished, Iterable<Line> live)? _paint;

  /// Lines of ours, each painted into the history once.
  final _said = <Line>[];
  var _noted = 0;

  /// A line of ours, such as a permission that was answered in another window.
  void note(String text) {
    _said.add([Span(disclose(text))]);
    _repaint();
  }

  Iterable<Line> _message(ChatMessage m) sync* {
    if (m.tool case final tool?) {
      yield [
        Span(
          oneRow('${_tool[tool.status]} ${tool.title}', size.columns),
          Style.code,
        ),
      ];
    } else if (m.role == MessageRole.agent) {
      yield* markdown(m.text);
    } else {
      yield [
        if (m.role == MessageRole.user) const Span('› ', Style.bold),
        Span(m.text),
      ];
    }
  }

  Iterable<Line> _prompt(PermissionQuestion q) sync* {
    yield [Span(oneRow(disclose(q.title), size.columns), Style.bold)];
    yield* _choice.lines();
    yield [Span(tr(_choice.selected == null ? 'choose' : 'confirm'))];
  }

  // A fence takes its contents with it. A list ends at a blank line
  // or the beginning of the next block.
  int _boundary(String text, int start) {
    var end = start, fenced = false, list = false;
    for (var i = start; i < text.length;) {
      final newline = text.indexOf('\n', i);
      if (newline < 0) break;
      final line = text.substring(i, newline);
      if (line.startsWith('\x60\x60\x60')) {
        fenced = !fenced;
        if (!fenced) end = newline + 1;
      } else if (!fenced) {
        if (line.trim().isEmpty) {
          end = newline + 1;
          list = false;
        } else if (RegExp(r'^([-*+] |\d+[.)] )').hasMatch(line)) {
          if (!list) end = i;
          list = true;
        }
      }
      i = newline + 1;
    }
    return end;
  }

  void render(
    void Function(Iterable<Line> finished, Iterable<Line> live) paint,
  ) {
    _paint = paint;
    final messages = session.messages;
    final active = session.currentTurn;
    final fixed = <Line>[], live = <Line>[];
    final start = _last == null ? 0 : messages.lastIndexOf(_last!) + 1;
    // Only the contiguous, settled prefix can move into history.
    if (_stream != null &&
        (start == messages.length || messages[start] != _stream)) {
      _stream = null;
      _committed = 0;
    }
    var blocked = false;
    for (final m in messages.skip(start)) {
      if (blocked) {
        live.addAll(_message(m));
        continue;
      }
      final running = active != null && m.turn == active.id;
      final status = m.tool?.status;
      if (running &&
          (status == ToolStatus.pending || status == ToolStatus.running)) {
        blocked = true;
        live.addAll(_message(m));
        continue;
      }
      if (m.role == MessageRole.agent &&
          m.tool == null &&
          (identical(m, _stream) || running && identical(m, messages.last))) {
        _stream = m;
        final text = m.text;
        if (_committed > text.length) _committed = text.length;
        final end = running && identical(m, messages.last)
            ? _boundary(text, _committed)
            : text.length;
        if (end > _committed) {
          final part = text.substring(_committed, end);
          fixed.addAll(
            markdown(
              part.endsWith('\n') ? part.substring(0, part.length - 1) : part,
            ),
          );
          _committed = end;
        }
        if (running && identical(m, messages.last)) {
          if (end < text.length) live.addAll(markdown(text.substring(end)));
          blocked = true;
          continue;
        }
        _stream = null;
        _committed = 0;
      } else {
        fixed.addAll(_message(m));
      }
      _last = m;
    }
    if (session.turns.lastOrNull case final turn?) {
      if (!turn.isRunning && turn != _ended) {
        _ended = turn;
        if (turn.outcome != TurnOutcome.completed) {
          fixed.add([
            Span(
              tr(turn.outcome == TurnOutcome.cancelled ? 'stopped' : 'failed'),
            ),
          ]);
        }
      }
    }
    if (session.plan.isNotEmpty) {
      live.add([Span(tr('plan'), Style.bold)]);
      for (final entry in session.plan) {
        live.add([Span('${_plan[entry.status]} ${entry.content}')]);
      }
    }
    if (_noted < _said.length) {
      fixed.addAll(_said.skip(_noted));
      _noted = _said.length;
    }
    final pending = session.pendingPermissions.firstOrNull;
    if (_question != pending) {
      _choice = Choice(
        pending == null
            ? const []
            : [for (final option in pending.options) _optionName(option)],
      );
      _question = pending;
      _quiet
        ..reset()
        ..start();
      if (pending != null) {
        fixed.add([
          Span(tr('permission'), Style.bold),
          Span(' · ' + disclose(pending.title)),
        ]);
        if (pending.detail case final detail?) {
          fixed.addAll(_barred(detail));
        }
        for (final change in pending.changes) {
          fixed.addAll(_changeLines(change));
        }
        if (pending.changesLeftOut > 0) {
          fixed.add([
            Span(tr('left_out', {'count': pending.changesLeftOut})),
          ]);
        }
        if (pending.reason case final reason?) {
          fixed.addAll(_barred(reason));
        }
      }
    }
    if (pending != null) {
      final rows = _prompt(pending).toList();
      _fits = rowsOf(rows, size.columns) <= size.rows;
      if (_fits) {
        live.addAll(rows);
      } else {
        live.add([Span(oneRow(tr('small'), size.columns))]);
      }
    } else if (session.pendingQuestions.isNotEmpty) {
      live.add([Span(tr('question'))]);
    } else {
      live.add([
        Span(
          tr(
            active == null
                ? 'ready'
                : active == _stopping
                ? 'stopping'
                : 'working',
          ),
        ),
      ]);
      live.addAll(input.lines());
    }
    paint(fixed, live);
  }

  void _repaint() {
    final paint = _paint;
    if (paint != null) render(paint);
  }

  /// Whether [stroke] ends the program: with nothing written, or with Ctrl+C again where the agent did not stop. A held key is not again.
  bool exits(Stroke stroke) {
    final id = keyTable.idOf(stroke);
    final turn = session.currentTurn;
    if (id == 'interrupt' && turn != null) {
      return turn == _stopping && _asked.elapsedMilliseconds >= 500;
    }
    return input.text.isEmpty && (id == 'exit' || id == 'interrupt');
  }

  Future<void> press(Stroke stroke) async {
    final id = keyTable.idOf(stroke);
    if (id == 'stop_turn_esc' || id == 'interrupt') {
      if (session.currentTurn case final turn?) {
        if (turn != _stopping) {
          _stopping = turn;
          _asked
            ..reset()
            ..start();
        }
        _repaint();
        await session.cancel();
      } else if (id == 'interrupt') {
        input.clear();
        _repaint();
      }
      return;
    }
    if (_question case final q?) {
      if (!_fits) return;
      if (_quiet.elapsedMilliseconds < 700) {
        _quiet.reset();
        // Enter would send. The draft keeps it as a new line until the question takes keys.
        input.press(stroke, confirm: false);
        _repaint();
        return;
      }
      final answer = _choice.press(stroke);
      if (answer != null &&
          identical(q, session.pendingPermissions.firstOrNull)) {
        session.choosePermission(q.options[answer]);
      }
      _repaint();
    } else if (session.pendingQuestions.isEmpty) {
      final prompt = input.press(stroke);
      if (prompt != null) {
        await session.send(prompt);
        await _untilSettled();
      }
    }
  }

  /// The running turn, until it ends. A piped line stays until its answer is on the screen.
  Future<void> _untilSettled() async {
    while (true) {
      final turn = session.currentTurn;
      if (turn == null || !turn.isRunning) return;
      final done = Completer<void>();
      void watch() {
        final current = session.currentTurn;
        if (current == null ||
            !identical(current, turn) ||
            !current.isRunning) {
          session.removeListener(watch);
          if (!done.isCompleted) done.complete();
        }
      }

      session.addListener(watch);
      watch();
      await done.future;
    }
  }
}
