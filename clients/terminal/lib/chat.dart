import 'dart:async';
import 'dart:io';

import 'editor.dart';

import 'package:canoa_client/brand.dart';
import 'package:canoa_client/chat/modes.dart' show choiceLabel;
import 'package:canoa_client/chat/session_options.dart'
    show OptionRole, optionIn;
import 'package:canoa_client/l10n/base_text.dart';
import 'package:caney_core/caney_core.dart' show AppWords;
import 'package:caney_core/chords.dart';
import 'package:caney_core/diff.dart';
import 'package:caney_tui/caney_tui.dart';
import 'package:coqui_acp/coqui_acp.dart';
import 'package:coqui_acp_chat/coqui_acp_chat.dart'
    hide Choice, OptionRole, optionIn;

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

/// How many files an `@` shows. The rest are counted.
const _mostFiles = 20;

/// The `/` or `@` token at the end of the text before the cursor.
final _completion = RegExp(r'(?:^|\s)([/@][^\s]*)$');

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
      if (line.kind == DiffKind.kept ||
          line.kind == DiffKind.added ||
          line.kind == DiffKind.removed)
        line,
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
  if (hidden > 0)
    yield [
      Span(tr('more_lines', {'count': hidden})),
    ];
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
  KeySpec(id: 'steer', what: 'Send now into the running turn', keys: 'Alt+S'),
  KeySpec(
    id: 'unqueue',
    what: 'Take the last waiting message back',
    keys: 'Alt+U',
  ),
  KeySpec(id: 'editor', what: 'Edit in an editor', keys: 'Alt+E'),
]);

/// `en`, or `es` when this program's locale is Spanish.
String terminalLanguage() =>
    Platform.localeName.toLowerCase().startsWith('es') ? 'es' : 'en';

/// The sentence [key] names (`ready`, or `terminal.ready`), with this build's names and the keys filled in.
String tr(String key, [Map<String, Object?> args = const {}]) {
  final full = key.contains('.') ? key : 'terminal.$key';
  final text = AppWords(terminalLanguage(), app: canoaWords, brand: canoaBrand)(
    full,
    args,
  );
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
String _planWord(PlanStatus status) => switch (status) {
  PlanStatus.done => tr('plan_done'),
  PlanStatus.running => tr('plan_doing'),
  PlanStatus.pending => tr('plan_todo'),
  PlanStatus.cancelled => tr('plan_cancelled'),
};

String _optionName(AcpPermissionOption option) => switch (option.kind) {
  'allow_once' ||
  'allow_always' ||
  'reject_once' ||
  'reject_always' => tr(option.kind),
  _ => disclose(option.name),
};

final class _Own {
  const _Own(this.name, this.words, {this.option});
  final String name;
  final String words;
  final ConfigOption? option;
}

class Conversation {
  Conversation(this.session);
  final ChatSession session;

  /// The screen's size for this frame. The program sets it before [render].
  TerminalSize size = (columns: 80, rows: 24);

  /// Plain lines: a completion list is numbered once, and moving the mark does not print it again.
  bool plain = false;

  /// The files an `@` offers for the text after it. Null offers none.
  Future<List<String>> Function(String prefix)? completeFiles;

  /// Opens another conversation. Null when the program, not the host, is the way in.
  Future<void> Function()? onNew;

  /// Opens the earlier conversation [id]. Null when the host is not the way in.
  Future<void> Function(String id)? onResume;

  /// The earlier conversations the host can open, newest first.
  Future<List<({String id, String label})>> Function()? listSessions;

  String? Function()? editorOf;
  Future<void> Function(Future<void> Function() work)? handTerminal;
  Future<void> Function(String program, List<String> args) runEditor =
      startEditor;

  Future<void> _edit() async {
    final chosen = editorOf == null ? configuredEditor() : editorOf!();
    if (chosen == null || chosen.trim().isEmpty) {
      note(tr('no_editor'));
      return;
    }
    try {
      final command = editorCommand(chosen);
      final hand = handTerminal;
      if (hand == null) throw StateError('No terminal to suspend');
      final text = await editDraft(input.text, command, hand, runEditor);
      _showRecalled(text);
      await _followInput();
    } on Exception {
      note(tr('editor_failed'));
    } on StateError {
      note(tr('editor_failed'));
    }
    _repaint();
  }

  bool? inFront;
  bool quiet = false;
  bool Function(String command)? osc;

  final _ran = <int>{};
  final _toldPermission = <int>{};
  final _toldQuestion = <int>{};

  void _watch(List<Line> fixed) {
    final away = !quiet && inFront == false;
    void notice(String key) {
      final text = tr(key);
      if (osc?.call('9;$text') != true) fixed.add([Span(text)]);
    }

    for (final turn in session.turns) {
      if (turn.isRunning) {
        _ran.add(turn.id);
      } else if (_ran.remove(turn.id) && away) {
        notice('notice_done');
      }
    }
    for (final question in session.pendingPermissions) {
      if (_toldPermission.add(question.id) && away) notice('notice_question');
    }
    for (final question in session.pendingQuestions) {
      if (_toldQuestion.add(question.id) && away) notice('notice_question');
    }
  }

  final input = InputLine(prompt: '› ');

  /// A multi-line paste, shown as one counted line until the draft changes.
  String? _paste;

  /// Where [Up] and [Down] are among this conversation's own messages. Null is the draft.
  int? _recallAt;
  String _recallDraft = '';
  PermissionQuestion? _question;
  Choice _choice = Choice(const []);
  Choice _offer = Choice(const []);
  PickList<String>? _picking;
  Choice _plainPick = Choice(const []);
  List<String> _pickValues = const [];
  Future<void> Function(String value)? _picked;
  var _pickPrinted = false;
  String _pickTitle = '';
  String? _offerToken;
  List<String> _labels = const [];
  List<String> _inserts = const [];
  var _hidden = 0;
  var _printed = false;
  var _fileGen = 0;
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

  /// The plan last drawn, and the snapshot already written into the history.
  List<PlanEntry> _planSeen = const [];
  String? _planWrote;

  /// The waiting lines already written in plain mode.
  String? _queueWrote;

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
    _foldPlan(fixed, live);
    _foldQueue(fixed, live);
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
    } else if (_picking != null) {
      _addPick(fixed, live);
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
      _syncOffers();
      _addOffers(fixed, live);
      live.addAll(_inputLines());
      if (_statusLine() case final status?) live.add([Span(status)]);
    }
    _watch(fixed);
    paint(fixed, live);
  }

  String? _tokenText() => _completion.firstMatch(input.before)?.group(1);

  void _syncOffers() {
    final token = _tokenText();
    if (token == null) {
      if (_labels.isNotEmpty || _offerToken != null) _clearOffers();
      return;
    }
    if (token.startsWith('/')) {
      _takeCommands();
    } else if (_offerToken != null && !_offerToken!.startsWith('@')) {
      _clearOffers();
    }
  }

  void _takeCommands() {
    final token = _tokenText();
    if (token == null || !token.startsWith('/')) return;
    final prefix = token.substring(1).toLowerCase();
    final agent = [
      for (final command in session.commands)
        if (command.name.toLowerCase().startsWith(prefix)) command,
    ];
    final own = [
      for (final command in _owns())
        if (!_agentOwns(command.name) &&
            command.name.toLowerCase().startsWith(prefix))
          command,
    ];
    _setOffers(
      token: token,
      labels: [
        for (final command in agent) _commandLabel(command),
        for (final command in own) _ownLabel(command),
      ],
      inserts: [
        for (final command in agent) '/${command.name} ',
        for (final command in own) '/${command.name} ',
      ],
      hidden: 0,
    );
  }

  String _commandLabel(AgentCommandInfo command) {
    final name = '/${disclose(command.name)}';
    final extra = [
      if (command.hint != null && command.hint!.trim().isNotEmpty)
        disclose(command.hint!.trim()),
      if (command.description.trim().isNotEmpty)
        disclose(command.description.trim()),
    ].join(' · ');
    return extra.isEmpty ? name : '$name  $extra';
  }

  String _ownLabel(_Own command) {
    final extra = command.option == null
        ? tr(command.words)
        : disclose(command.option!.label);
    return '/${command.name}  $extra';
  }

  bool _agentOwns(String name) => session.commands.any(
    (command) => command.name.toLowerCase() == name.toLowerCase(),
  );

  List<_Own> _owns() {
    final owns = <_Own>[];
    final seen = <String>{};
    void add(ConfigOption? option, String name, String words) {
      if (option == null) return;
      if (name.toLowerCase() == 'agent' || option.id.toLowerCase() == 'agent') {
        return;
      }
      if (!seen.add(name.toLowerCase())) return;
      owns.add(_Own(name, words, option: option));
    }

    add(optionIn(session.options, OptionRole.model), 'model', 'cmd_model');
    add(optionIn(session.options, OptionRole.mode), 'mode', 'cmd_mode');
    final effort = optionIn(session.options, OptionRole.effort);
    if (effort != null) add(effort, effort.id, 'cmd_effort');
    for (final option in session.options) {
      if (roleOf(option) == OptionRole.other) {
        add(option, option.id, 'cmd_option');
      }
    }
    owns
      ..add(const _Own('help', 'cmd_help'))
      ..add(const _Own('new', 'cmd_new'))
      ..add(const _Own('resume', 'cmd_resume'));
    return owns;
  }

  void _addPick(List<Line> fixed, List<Line> live) {
    if (plain) {
      if (_pickPrinted) return;
      _pickPrinted = true;
      fixed.add([Span(_pickTitle, Style.bold)]);
      fixed.addAll(_plainPick.lines());
      return;
    }
    final rows = size.rows > 4 ? size.rows - 2 : 3;
    live.add([Span(_pickTitle, Style.bold)]);
    live.addAll(_picking!.lines(columns: size.columns, rows: rows));
  }

  void _openPick(
    String title,
    List<PickItem<String>> items,
    Future<void> Function(String value) onPick,
  ) {
    _pickTitle = title;
    _picking = PickList(items);
    _plainPick = Choice([
      for (final item in items)
        item.detail.isEmpty ? item.label : '${item.label}  ${item.detail}',
    ]);
    _pickValues = [for (final item in items) item.value];
    _pickPrinted = false;
    _picked = onPick;
    input.clear();
    _clearOffers();
  }

  void _closePick() {
    _picking = null;
    _plainPick = Choice(const []);
    _pickValues = const [];
    _picked = null;
    _pickPrinted = false;
    _pickTitle = '';
  }

  Future<void> _pressPick(Stroke stroke) async {
    String? value;
    if (plain) {
      final answer = _plainPick.press(stroke);
      if (answer != null && answer < _pickValues.length) {
        value = _pickValues[answer];
      }
    } else {
      value = _picking?.press(stroke)?.value;
    }
    if (value == null) {
      _repaint();
      return;
    }
    final done = _picked;
    _closePick();
    _repaint();
    if (done != null) await done(value);
    _repaint();
  }

  Future<void> _submit(String prompt) async {
    final slash = _slash(prompt);
    if (slash != null && !_agentOwns(slash.$1)) {
      final own = _owns()
          .where((command) => command.name.toLowerCase() == slash.$1)
          .firstOrNull;
      if (own != null) {
        await _runOwn(own, slash.$2);
        _repaint();
        return;
      }
    }
    await session.send(prompt);
    await _untilSettled();
  }

  (String, String)? _slash(String text) {
    final match = RegExp(r'^/(\S+)(?:\s+([\s\S]*))?$').firstMatch(text.trim());
    if (match == null) return null;
    return (match.group(1)!.toLowerCase(), (match.group(2) ?? '').trim());
  }

  Future<void> _runOwn(_Own command, String rest) async {
    switch (command.name) {
      case 'help':
        _help();
      case 'new':
        final open = onNew;
        if (open == null) {
          note(tr('host_only'));
          return;
        }
        await open();
      case 'resume':
        await _resume(rest);
      default:
        final option = command.option;
        if (option == null) return;
        _openPick(disclose(option.label), [
          for (final choice in option.choices)
            if (choice.selectable)
              PickItem(
                choice.value,
                label: disclose(choiceLabel(roleOf(option), choice)),
                detail: choice.description == null
                    ? ''
                    : disclose(choice.description!),
              ),
        ], (value) => session.choose(option, value));
    }
  }

  Future<void> _resume(String rest) async {
    final open = onResume;
    final list = listSessions;
    if (open == null || list == null) {
      note(tr('host_only'));
      return;
    }
    if (rest.isNotEmpty) {
      await open(rest);
      return;
    }
    final sessions = await list();
    if (sessions.isEmpty) {
      note(tr('resume_empty'));
      return;
    }
    _openPick(tr('sessions'), [
      for (final session in sessions)
        PickItem(session.id, label: disclose(session.label)),
    ], open);
  }

  void _help() {
    for (final spec in keyTable.specs) {
      final keys = keyTable.keys(spec.id);
      if (keys.isEmpty) continue;
      note('$keys  ${tr('key.${spec.id}')}');
    }
    for (final command in _owns()) {
      if (_agentOwns(command.name)) continue;
      note('/${command.name}  ${tr(command.words)}');
    }
  }

  Future<void> _followInput() async {
    final token = _tokenText();
    if (token == null || token.startsWith('/')) {
      _fileGen++;
      _syncOffers();
      return;
    }
    if (_offerToken != null && !_offerToken!.startsWith('@')) _clearOffers();
    final prefix = token.substring(1);
    final gen = ++_fileGen;
    final files = completeFiles;
    if (files == null) {
      _clearOffers();
      return;
    }
    List<String> found;
    try {
      found = await files(prefix);
    } on Object {
      found = const [];
    }
    if (gen != _fileGen || _tokenText() != token) return;
    final shown = found.take(_mostFiles).toList();
    _setOffers(
      token: token,
      labels: [for (final path in shown) disclose(path)],
      inserts: [
        for (final path in shown) path.endsWith('/') ? '@$path' : '@$path ',
      ],
      hidden: found.length - shown.length,
    );
  }

  void _setOffers({
    required String token,
    required List<String> labels,
    required List<String> inserts,
    required int hidden,
  }) {
    final keep = _offerToken == token ? _offer.selected : null;
    final same =
        _offerToken == token && _hidden == hidden && _sameText(_labels, labels);
    _offerToken = token;
    _labels = labels;
    _inserts = inserts;
    _hidden = hidden;
    if (same) return;
    _offer = Choice(labels);
    if (keep != null && keep < labels.length) _offer.selected = keep;
    _printed = false;
  }

  void _clearOffers() {
    _fileGen++;
    _offerToken = null;
    _labels = const [];
    _inserts = const [];
    _hidden = 0;
    _offer = Choice(const []);
    _printed = false;
  }

  void _accept() {
    if (_inserts.isEmpty) return;
    final match = _completion.firstMatch(input.before);
    if (match == null) return;
    final text = match.group(1)!;
    final index = _offer.selected ?? 0;
    if (index < 0 || index >= _inserts.length) return;
    input.before = input.before.replaceRange(
      match.end - text.length,
      match.end,
      _inserts[index],
    );
    _clearOffers();
  }

  void _addOffers(List<Line> fixed, List<Line> live) {
    if (_labels.isEmpty) return;
    final rows = <Line>[
      ...(plain ? Choice(_labels).lines() : _offer.lines()),
      if (_hidden > 0)
        [
          Span(tr('more_files', {'count': _hidden})),
        ],
    ];
    if (!plain) {
      live.addAll(rows);
      return;
    }
    if (_printed) return;
    _printed = true;
    fixed.addAll(rows);
  }

  String? _statusLine() {
    final parts = <String>[];
    final model = optionIn(session.options, OptionRole.model);
    final mode = optionIn(session.options, OptionRole.mode);
    if (model != null)
      parts.add(disclose(_currentLabel(OptionRole.model, model)));
    if (mode != null) parts.add(disclose(_currentLabel(OptionRole.mode, mode)));
    final left = _left();
    if (left != null) parts.add(left);
    if (parts.isEmpty) return null;
    return parts.join(' · ');
  }

  String _currentLabel(OptionRole role, ConfigOption option) {
    for (final one in option.choices) {
      if (one.value == option.current) return choiceLabel(role, one);
    }
    return option.current;
  }

  /// What is left, as the agent said it: of the allowance nearest its end, else of the context.
  String? _left() {
    final report = session.usageReport;
    if (report != null) {
      final model = optionIn(session.options, OptionRole.model)?.current;
      final left = allowanceLeft(report, model);
      if (left != null) return tr('left', {'n': left});
    }
    final percent = session.usage.percent;
    if (percent == null) return null;
    return tr('context', {'n': (100 - percent).clamp(0, 100)});
  }

  /// The steps, while they change. One copy reaches the history when the plan ends or its steps change as a whole.
  void _foldPlan(List<Line> fixed, List<Line> live) {
    final now = session.plan;
    final running = session.currentTurn?.isRunning ?? false;
    final ended =
        now.isEmpty ||
        !running ||
        now.every(
          (entry) =>
              entry.status == PlanStatus.done ||
              entry.status == PlanStatus.cancelled,
        );
    final whole =
        _planSeen.isNotEmpty && _planContents(now) != _planContents(_planSeen);
    if (whole && !plain) _commitPlan(fixed, _planSeen);
    if (plain && now.isNotEmpty && (_planSeen.isEmpty || whole)) {
      _commitPlan(fixed, now);
    }
    if (ended) _commitPlan(fixed, now.isEmpty ? _planSeen : now);
    final show = ended || plain ? const <PlanEntry>[] : List<PlanEntry>.of(now);
    _planSeen = now.isEmpty ? const [] : List<PlanEntry>.of(now);
    if (show.isNotEmpty) live.addAll(_planLines(show));
  }

  void _commitPlan(List<Line> fixed, List<PlanEntry> plan) {
    if (plan.isEmpty) return;
    final signature = _planFull(plan);
    if (signature == _planWrote) return;
    _planWrote = signature;
    fixed.addAll(_planLines(plan));
  }

  List<Line> _planLines(List<PlanEntry> plan) => [
    [Span(tr('plan'), Style.bold)],
    for (var i = 0; i < plan.length; i++)
      [
        Span(
          '${i + 1}  ${_planWord(plan[i].status)}  ${oneRow(disclose(plan[i].content), size.columns)}',
        ),
      ],
  ];

  String _planContents(List<PlanEntry> plan) => plan
      .map((entry) => '${entry.content.length}:${entry.content}')
      .join('\u0001');

  String _planFull(List<PlanEntry> plan) => plan
      .map(
        (entry) =>
            '${entry.status.name}:${entry.content.length}:${entry.content}',
      )
      .join('\u0001');

  /// What waits for this turn. Plain mode writes it once per change.
  void _foldQueue(List<Line> fixed, List<Line> live) {
    final waiting = session.queue;
    final held = session.queueHeld;
    if (waiting.isEmpty && held == null) {
      _queueWrote = null;
      return;
    }
    final lines = <Line>[
      if (waiting.isNotEmpty) [Span(tr('waiting'), Style.bold)],
      for (var i = 0; i < waiting.length; i++)
        [Span('${i + 1}  ${oneRow(disclose(waiting[i].text), size.columns)}')],
      if (held != null) [Span(_heldWord(held))],
    ];
    if (plain) {
      final signature =
          '${waiting.map((message) => '${message.text.length}:${message.text}').join('\u0001')}|$held';
      if (signature == _queueWrote) return;
      _queueWrote = signature;
      fixed.addAll(lines);
      return;
    }
    live.addAll(lines);
  }

  String _heldWord(String held) => switch (held) {
    'the turn was stopped' => tr('queue_stopped'),
    'the turn failed' => tr('queue_failed'),
    _ => disclose(held),
  };

  /// Sends the draft into the running turn. The words say so when the agent cannot take it, and the draft stays.
  Future<void> _steer() async {
    final text = input.text;
    if (text.trim().isEmpty) return;
    if (session.currentTurn?.isRunning != true) {
      note(tr('cannot_steer'));
      return;
    }
    input.clear();
    try {
      await session.steer(text);
    } on Object {
      input.before = text;
      input.after = '';
      note(tr('cannot_steer'));
    }
    _repaint();
  }

  List<Line> _inputLines() {
    final paste = _paste;
    if (paste != null && input.text == paste) {
      final count = '\n'.allMatches(paste).length + 1;
      return [
        [
          Span('${input.prompt}${tr('pasted', {'count': count})}'),
        ],
      ];
    }
    return input.lines();
  }

  List<String> _ownMessages() => [
    for (final message in session.messages)
      if (message.role == MessageRole.user &&
          message.tool == null &&
          message.text.isNotEmpty)
        message.text,
  ];

  /// Up and Down. On the first or last row they walk this conversation's messages. Between those rows they move in the draft.
  void _walk(bool down) {
    final collapsed = _paste != null && input.text == _paste;
    final first = collapsed || !input.before.contains('\n');
    final last = collapsed || !input.after.contains('\n');
    if (!down && !first) {
      _shiftRow(false);
      return;
    }
    if (down && !last) {
      _shiftRow(true);
      return;
    }
    if (!down) {
      _older();
      return;
    }
    _newer();
  }

  void _shiftRow(bool down) {
    if (down) {
      final at = input.after.indexOf('\n');
      if (at < 0) return;
      input.before += input.after.substring(0, at + 1);
      input.after = input.after.substring(at + 1);
      return;
    }
    final at = input.before.lastIndexOf('\n');
    if (at < 0) return;
    input.after = input.before.substring(at) + input.after;
    input.before = input.before.substring(0, at);
  }

  void _older() {
    final said = _ownMessages();
    if (said.isEmpty) return;
    if (_recallAt == null) {
      _recallDraft = input.text;
      _recallAt = said.length;
    }
    if (_recallAt == 0) return;
    _recallAt = _recallAt! - 1;
    _showRecalled(said[_recallAt!]);
  }

  void _newer() {
    final at = _recallAt;
    if (at == null) return;
    final said = _ownMessages();
    final next = at + 1;
    if (next >= said.length) {
      _recallAt = null;
      _showRecalled(_recallDraft);
      return;
    }
    _recallAt = next;
    _showRecalled(said[next]);
  }

  void _showRecalled(String text) {
    _paste = null;
    input.before = text;
    input.after = '';
  }

  /// The last waiting message, back into an empty draft. A draft that already has text is left as it is.
  void _takeBack() {
    if (session.queue.isEmpty || input.text.trim().isNotEmpty) return;
    final last = session.queue.last;
    final text = last.text;
    if (!session.unqueue(last)) return;
    input.before = text;
    input.after = '';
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
    if (stroke.focus case final focus?) {
      inFront = focus;
      _repaint();
      return;
    }
    final id = keyTable.idOf(stroke);
    if (_picking != null) {
      if (id == 'stop_turn_esc' || id == 'interrupt') {
        _closePick();
        _repaint();
        return;
      }
      await _pressPick(stroke);
      return;
    }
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
      if (id == 'editor') {
        await _edit();
        return;
      }
      if (id == 'steer') {
        await _steer();
        return;
      }
      if (id == 'unqueue') {
        _takeBack();
        _repaint();
        return;
      }
      if (stroke.pasted) {
        if (stroke.text.isNotEmpty) {
          input.before += stroke.text;
          _recallAt = null;
          _paste = input.text.contains('\n') ? input.text : null;
          await _followInput();
        }
        _repaint();
        return;
      }
      final chord = stroke.chord;
      if (_inserts.isNotEmpty &&
          (chord == const Chord('Up') || chord == const Chord('Down'))) {
        _offer.press(stroke);
        _repaint();
        return;
      }
      if (_inserts.isNotEmpty && chord == const Chord('Tab')) {
        _accept();
        _repaint();
        return;
      }
      if (id == 'recall_prompt' || id == 'next_prompt') {
        _walk(id == 'next_prompt');
        _repaint();
        return;
      }
      final prompt = input.press(stroke);
      _recallAt = null;
      if (_paste != null && input.text != _paste) _paste = null;
      if (prompt != null) {
        _clearOffers();
        _repaint();
        await _submit(prompt);
        return;
      }
      await _followInput();
      _repaint();
    }
  }

  bool _sameText(List<String> a, List<String> b) {
    if (a.length != b.length) return false;
    for (var i = 0; i < a.length; i++) {
      if (a[i] != b[i]) return false;
    }
    return true;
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

/// The percent left of the allowance nearest its end among those of [report] that cover [model]; null when none says.
int? allowanceLeft(UsageReport report, String? model) {
  int? most;
  for (final bucket in report.buckets) {
    if (bucket.isDisabled) continue;
    final covered = bucket.models;
    if (covered.kind == 'only' && !covered.models.contains(model)) continue;
    final used = bucket.isExhausted ? 1000 : bucket.fractionPermille;
    if (used != null && (most == null || used > most)) most = used;
  }
  return most == null ? null : (1000 - most) ~/ 10;
}
