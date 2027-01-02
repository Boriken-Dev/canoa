import 'dart:async';
import 'dart:convert';
import 'dart:io';

import 'package:canoa_client/acp/local_agent.dart';
import 'package:canoa_client/chat/attachments.dart';
import 'package:canoa_client/roles/role_models.dart';
import 'package:canoa_client/usage/usage_host.dart';

import 'accounts_panel.dart';
import 'conversation_handoff.dart';
import 'editor.dart';
import 'for_you.dart';
import 'keys.dart';
import 'pictures.dart';
import 'roles_panel.dart';
import 'subagents.dart';
import 'usage_panel.dart';

import 'package:canoa_client/acp/child_view.dart'
    show ChildView, isDelegationCall;
import 'package:canoa_client/brand.dart';
import 'package:canoa_client/chat/modes.dart' show choiceLabel;
import 'package:canoa_client/chat/session_options.dart'
    show OptionRole, optionIn;
import 'package:canoa_client/l10n/base_text.dart';
import 'package:caney_core/caney_core.dart' show AppWords;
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

/// How many files an `@` shows. The rest are counted.
const _mostFiles = 20;

/// The `/` or `@` token at the end of the text before the cursor.
final _completion = RegExp(r'(?:^|\s)([/@][^\s]*)$');

class _DiffWords extends DiffWords {
  const _DiffWords();

  @override
  String get none => tr('diff.none');
  @override
  String folded(int count) => tr('diff.folded', {'count': count});
  @override
  String skipped(int count) => tr('diff.skipped', {'count': count});
  @override
  String more(int count, int changed) =>
      tr('diff.more', {'count': count, 'changed': changed});
  @override
  String moreCharacters(int count) => tr('diff.characters', {'count': count});
  @override
  String get tooLarge => tr('diff.large');
  @override
  String get rough => tr('diff.rough');
  @override
  String get cut => tr('diff.cut');
  @override
  String get onlySpaces => tr('diff.spaces');
  @override
  String onlyLineEnd(String from, String to) =>
      tr('diff.only_end', {'from': from, 'to': to});
  @override
  String lineEndChanged(String from, String to) =>
      tr('diff.end_changed', {'from': from, 'to': to});
  @override
  String lineEndIs(String ending) => tr('diff.end_is', {'ending': ending});
  @override
  String get noLineEnd => tr('diff.no_end');
  @override
  String get noNewline => tr('diff.no_newline');
  @override
  String get uncounted => tr('diff.uncounted');
  @override
  String get newFile => tr('diff.new');
  @override
  String get deletedFile => tr('diff.deleted');
  @override
  String renamed(String from, String to) =>
      tr('diff.renamed', {'from': from, 'to': to});
  @override
  String copied(String from, String to) =>
      tr('diff.copied', {'from': from, 'to': to});
}

class _Changes {
  _Changes(Iterable<ToolChange> changes)
    : _files = [
        for (final change in changes)
          switch (change) {
            ToolDiff(:final path, :final oldText, :final newText) => (
              paths: [path],
              diff: compareTexts(oldText ?? '', newText),
            ),
            ToolPatch(:final text, :final paths) => (
              paths: paths,
              diff: text.isEmpty ? null : readDiff(text),
            ),
          },
      ];

  final List<({List<String> paths, TextDiff? diff})> _files;
  int? _columns;
  late ({List<Line> lines, bool whole}) _preview;

  ({List<Line> lines, bool whole}) preview(int columns) {
    if (_columns != columns) {
      _preview = _draw(columns, rows: 40);
      _columns = columns;
    }
    return _preview;
  }

  List<Line> whole(int columns) => _draw(columns).lines;

  ({List<Line> lines, bool whole}) _draw(int columns, {int? rows}) {
    final lines = <Line>[];
    var whole = true;
    for (final (:paths, :diff) in _files) {
      if (diff == null) {
        for (final path in paths.where((path) => path.isNotEmpty)) {
          lines.addAll(_barred(path));
        }
        continue;
      }
      final change = diffLines(
        diff,
        // A patch that names its file draws the name itself.
        path: diff.lines.any((line) => line.kind == DiffKind.file)
            ? null
            : paths.singleOrNull,
        columns: columns,
        rows: rows,
        around: rows == null ? null : 3,
        words: const _DiffWords(),
      );
      for (final line in change.lines) {
        lines.add([
          for (final span in line)
            Span(span.text, switch (span.style) {
              Style.added || Style.removed => Style.normal,
              Style.addedPart || Style.removedPart => Style.cursor,
              Style.warning => Style.bold,
              _ => span.style,
            }),
        ]);
      }
      whole = whole && change.whole;
    }
    return (lines: lines, whole: whole);
  }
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
      meta: q.meta,
      withdrawn: q.withdrawn,
    );

bool terminalIsPlain(bool plain, [TerminalDrive? drive]) =>
    plain ||
    (drive == null
        ? !stdout.hasTerminal || Platform.environment['TERM'] == 'dumb'
        : !drive.terminal || drive.term == 'dumb');

/// `en`, or `es` when this program's locale is Spanish.
String terminalLanguage() =>
    Platform.localeName.toLowerCase().startsWith('es') ? 'es' : 'en';

/// The sentence [key] names (`ready`, or `terminal.ready`), with this build's names and the keys filled in.
String tr(
  String key, [
  Map<String, Object?> args = const {},
  TerminalKeys? bindings,
]) {
  final full =
      key.startsWith('terminal.') ||
          key.startsWith('asks.') ||
          key.startsWith('children.') ||
          key.startsWith('session.state.') ||
          key.startsWith('role.') ||
          key.startsWith('roles.') ||
          key.startsWith('usage.') ||
          key.startsWith('accounts.')
      ? key
      : 'terminal.$key';
  final text = AppWords(terminalLanguage(), app: canoaWords, brand: canoaBrand)(
    full,
    args,
  );
  if (args.isNotEmpty) return text;
  final table = bindings ?? defaultKeys;
  return text.replaceAllMapped(RegExp(r'\{(\w+)\}'), (match) {
    final id = match[1]!;
    if (!table.configurable(id)) return match[0]!;
    final keys = table.keys(id);
    return keys.isEmpty ? tr('key_unbound') : keys;
  });
}

final _mark = RegExp(r'^( *)(?:│ (?:[+-] |@@ |  )|[•│>+-] |\d+[.)] )');

RegExpMatch? _markOf(Line line) =>
    _mark.firstMatch(line.firstOrNull?.text ?? '');

/// Display width of [text] (already cleaned, with no spaces, tabs or newlines),
/// measured with `caney_tui`'s own width rules.
int _wordWidth(String text) {
  if (text.isEmpty) return 0;
  var ascii = true;
  for (var i = 0; i < text.length; i++) {
    if (text.codeUnitAt(i) >= 128) {
      ascii = false;
      break;
    }
  }
  if (ascii) return text.length;
  if (text.length == 1) return cells(text);
  final max = text.length * 2;
  final full = oneRow(text, max).length;
  if (full == 0) return 0;
  var low = 0;
  var high = max;
  while (low < high) {
    final mid = (low + high) >> 1;
    if (oneRow(text, mid).length == full) {
      high = mid;
    } else {
      low = mid + 1;
    }
  }
  return low;
}

/// Breaks one prose [line] at spaces into rows that fit [columns], keeping span
/// styles and the hanging indent of lists and quotes. A single word wider than
/// [columns] stays whole on its row so the terminal wraps it without a break.
Iterable<Line> wrapProse(Line line, int columns) sync* {
  if (columns < 1) {
    yield line;
    return;
  }
  final prefix = _markOf(line);
  final indent = (prefix?.end ?? 0) + 2 <= columns ? prefix?.end ?? 0 : 0;
  final bar = prefix != null && prefix[0]!.startsWith('│', prefix[1]!.length);
  final barText = bar ? '${prefix[1]}│'.padRight(indent) : '';
  final barStyle = bar ? line.first.style : Style.normal;

  var row = <Span>[];
  var column = 0;

  void add(String text, Style style) {
    if (text.isEmpty) return;
    if (row.isNotEmpty && row.last.style == style) {
      row[row.length - 1] = Span(row.last.text + text, style);
    } else {
      row.add(Span(text, style));
    }
  }

  Line take() {
    final built = row.isEmpty ? <Span>[const Span('')] : row;
    if (column > columns && _markOf(built) != null) {
      built.insert(0, const Span(''));
    }
    row = <Span>[];
    column = 0;
    return built;
  }

  void hang() {
    if (indent == 0) return;
    add(bar ? barText : ' ' * indent, bar ? barStyle : Style.normal);
    column = indent;
  }

  final word = <(String, Style)>[];
  var width = 0;
  var spaces = 0;
  var spaceStyle = Style.normal;

  Iterable<Line> flush() sync* {
    if (word.isEmpty) return;
    if (column > 0 &&
        column + spaces > indent &&
        column + spaces + width > columns) {
      yield take();
      hang();
      spaces = 0;
    }
    if (spaces > 0) {
      add(' ' * spaces, spaceStyle);
      column += spaces;
      spaces = 0;
    }
    for (final (part, style) in word) {
      add(part, style);
    }
    column += width;
    word.clear();
    width = 0;
  }

  for (final span in line) {
    final text = clean(span.text);
    var start = 0;
    for (var i = 0; i < text.length; i++) {
      final code = text.codeUnitAt(i);
      if (code != 0x20 && code != 0x09 && code != 0x0a) continue;
      if (i > start) {
        final part = text.substring(start, i);
        word.add((part, span.style));
        width += _wordWidth(part);
      }
      start = i + 1;
      yield* flush();
      if (code == 0x0a) {
        if (spaces > 0) {
          add(' ' * spaces, spaceStyle);
          column += spaces;
        }
        yield take();
        spaces = 0;
      } else {
        if (spaces == 0) {
          spaceStyle = span.style;
        } else if (spaceStyle != span.style) {
          spaceStyle = Style.normal;
        }
        spaces += code == 0x09 ? 4 - (column + spaces) % 4 : 1;
        if (column <= columns && column + spaces > columns) {
          add(' ' * (columns - column), spaceStyle);
          column = columns;
          yield take();
          hang();
          spaces = 0;
        }
      }
    }
    if (start < text.length) {
      final part = text.substring(start);
      word.add((part, span.style));
      width += _wordWidth(part);
    }
  }
  yield* flush();
  if (spaces > 0) {
    add(' ' * spaces, spaceStyle);
    column += spaces;
  }
  yield take();
}

final _inline = RegExp(
  r'\x60([^\x60]+)\x60|\*\*(.+?)\*\*|__(.+?)__|\*([^*]+)\*|_([^_]+)_',
);
Iterable<Line> markdown(String text, {int? columns}) sync* {
  var fenced = false;
  for (var line in clean(text).split('\n')) {
    if (line.startsWith('\x60\x60\x60')) {
      fenced = !fenced;
      continue;
    }
    if (fenced || line.startsWith('    ')) {
      final code = [Span(line, Style.bold)];
      // A leading mark would make caney_tui break the code line itself.
      yield columns != null && _markOf(code) != null
          ? [const Span(''), ...code]
          : code;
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
          match[4] != null || match[5] != null ? Style.dim : Style.bold,
        ),
      );
      offset = match.end;
    }
    final built = [...spans, Span(line.substring(offset), base)];
    if (columns == null) {
      yield built;
    } else {
      yield* wrapProse(built, columns);
    }
  }
}

/// The content of the last fenced or 4-space indented code block in [text], or null.
String? _lastCodeBlock(String text) {
  final lines = text.replaceAll('\r\n', '\n').split('\n');
  String? last;
  String? fenceChar;
  var fenceLength = 0;
  final block = <String>[];
  var indented = false;

  void finishIndented() {
    if (!indented) return;
    indented = false;
    final content = block.join('\n');
    block.clear();
    if (content.isNotEmpty) last = content;
  }

  for (final line in lines) {
    if (fenceChar != null) {
      final close = RegExp(
        '^ {0,3}${RegExp.escape(fenceChar)}{$fenceLength,}[ \\t]*\$',
      );
      if (close.hasMatch(line)) {
        final content = block.join('\n');
        block.clear();
        if (content.isNotEmpty) last = content;
        fenceChar = null;
        fenceLength = 0;
      } else {
        block.add(line);
      }
      continue;
    }
    final open = RegExp(r'^ {0,3}(`{3,}|~{3,})').firstMatch(line);
    if (open != null) {
      final marker = open.group(1)!;
      final rest = line.substring(open.end);
      if (marker[0] != '`' || !rest.contains('`')) {
        finishIndented();
        fenceChar = marker[0];
        fenceLength = marker.length;
        block.clear();
        continue;
      }
    }
    if (line.startsWith('    ')) {
      indented = true;
      block.add(line.substring(4));
    } else {
      finishIndented();
    }
  }
  if (fenceChar != null) {
    final content = block.join('\n');
    if (content.isNotEmpty) last = content;
  } else {
    finishIndented();
  }
  return last;
}

int _lineCount(String text) {
  final normalized = text.replaceAll('\r\n', '\n');
  final trimmed = normalized.endsWith('\n')
      ? normalized.substring(0, normalized.length - 1)
      : normalized;
  return '\n'.allMatches(trimmed).length + 1;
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

final class _PendingRoleAsk {
  _PendingRoleAsk({
    required this.ask,
    required this.fromLabel,
    required this.toLabel,
    required this.onContinue,
    this.onDismiss,
  });

  final RoleAsk ask;
  final String fromLabel;
  final String toLabel;
  final Future<void> Function() onContinue;
  final void Function()? onDismiss;
  bool written = false;
}

String _clockTime(DateTime at) {
  final local = at.toLocal();
  return '${local.hour.toString().padLeft(2, '0')}:${local.minute.toString().padLeft(2, '0')}';
}

class Conversation {
  Conversation(this.session, {TerminalKeys? keys, Subagents? subagents})
    : keys = keys ?? defaultKeys,
      subagents = subagents ?? Subagents(session);

  final TerminalKeys keys;

  String _hint(String key) => tr(key, const {}, plain ? defaultKeys : keys);
  final ChatSession session;
  final Subagents subagents;
  final _finishedChildren = <String>{};
  Timer? _childClock;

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

  void Function()? onSessions;
  Future<void> Function()? onClose;

  Future<ConversationHandoff> Function()? handoff;

  /// The earlier conversations the host can open, newest first.
  Future<List<({String id, String label})>> Function()? listSessions;

  ForYou? forYou;
  UsagePanel? usagePanel;
  AccountsPanel? accountsPanel;
  RolesPanel? rolesPanel;

  /// Latest host usage report for this conversation's account, merged with [ChatSession.usageReport] for the status line.
  UsageReport? accountUsage;

  /// `[usage] warn_permille`: from this many thousandths used the status line names what is left of the tightest limit.
  int warnPermille = defaultWarnPermille;

  /// Clock used for local refill times and checking whether a usage window has reset.
  DateTime Function() clock = DateTime.now;

  _PendingRoleAsk? _roleAsk;
  Choice _roleAskChoice = Choice(const []);
  NumberedList<int>? _roleAskPlain;
  final _roleAskQuiet = Stopwatch();

  /// Whether a role handover question (`roles/ask`) is waiting on this conversation.
  bool get hasRoleAsk => _roleAsk != null;

  /// Shows a `roles/ask` question with Continue / Not now choices, in the way a permission does.
  void askRoleMove(
    RoleAsk ask, {
    required String fromLabel,
    required String toLabel,
    required Future<void> Function() onContinue,
    void Function()? onDismiss,
  }) {
    _roleAsk = _PendingRoleAsk(
      ask: ask,
      fromLabel: fromLabel,
      toLabel: toLabel,
      onContinue: onContinue,
      onDismiss: onDismiss,
    );
    final labels = [tr('role.ask_continue'), tr('role.ask_not_now')];
    _roleAskChoice = Choice(labels);
    _roleAskPlain = NumberedList([
      for (final (i, label) in labels.indexed) PickItem(i, label: label),
    ], again: tr('pick_again'));
    _roleAskQuiet
      ..reset()
      ..start();
    _repaint();
  }

  /// Closes a pending `roles/ask` question when the host withdraws it (`roles/withdrawn`).
  void withdrawRoleAsk() {
    if (_roleAsk == null) return;
    _roleAsk = null;
    _roleAskPlain = null;
    note(tr('role_ask_withdrawn'));
  }

  /// Records a one-line notice that the host moved this conversation to another member of its role (`roles/moved`).
  void noteRoleMoved(
    RoleMoved moved, {
    required String roleTitle,
    String? fromLabel,
    required String toLabel,
    DateTime? at,
  }) {
    _roleAsk = null;
    _roleAskPlain = null;
    final time = _clockTime((at ?? clock()).toLocal());
    final base = fromLabel == null
        ? tr('role.moved_to', {'role': roleTitle, 'to': toLabel, 'time': time})
        : tr('role.moved', {
            'role': roleTitle,
            'from': fromLabel,
            'to': toLabel,
            'time': time,
          });
    final line = moved.losses.isEmpty
        ? base
        : '$base · ${tr('role.losses_count', {'count': moved.losses.length})}';
    note(line);
  }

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
      _pruneImages();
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

  /// Only the front conversation may draw, including after an asynchronous key action.
  void hide() {
    _paint = null;
    _childClock?.cancel();
    _childClock = null;
  }

  void showAgain() {
    _ran.removeWhere(
      (id) => !session.turns.any((turn) => turn.id == id && turn.isRunning),
    );
    _toldPermission.addAll(
      session.pendingPermissions.map((question) => question.id),
    );
    _toldQuestion.addAll(
      session.pendingQuestions.map((question) => question.id),
    );
  }

  final _ran = <int>{};
  final _toldPermission = <int>{};
  final _toldQuestion = <int>{};

  void _watch(List<Line> fixed) {
    final away = !quiet && inFront == false;
    void notice(String key, {bool send = true}) {
      final text = tr(key);
      if (!send || osc?.call('9;$text') != true) fixed.add([Span(text)]);
    }

    if (forYou?.takeNotice() == true && !quiet) {
      notice('notice_foryou', send: away);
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

  bool takesImages = false;
  ClipboardReader clipboard = readClipboardPicture;
  var _imageNumber = 0;
  final _draftImages = <String, Attachment>{};
  final _imagePaths = <String, String>{};
  final _clipboardHistory = <String, Attachment>{};
  Map<String, Attachment> _recallImages = const {};

  Future<void>? _draftWork;

  Future<void> _holdDraft(Future<void> Function() work) async {
    final done = Completer<void>();
    _draftWork = done.future;
    try {
      await work();
    } finally {
      _draftWork = null;
      done.complete();
    }
  }

  Future<void> _pasteIntoDraft(String text) async {
    if (text.isEmpty) return;
    try {
      final picture = await droppedPicture(text, folder: session.cwd);
      if (picture != null) {
        _insertPicture(picture);
      } else {
        input.before += text;
        _pruneImages();
        _recallAt = null;
        _paste = input.text.contains('\n') ? input.text : null;
      }
      await _followInput();
    } on PictureTooLarge {
      _pictureTooLarge();
    }
    _repaint();
  }

  Future<void> _clipboardImage() async {
    try {
      final picture = await clipboardPicture(clipboard, tr('clipboard_name'));
      if (picture == null) {
        note(tr('clipboard_empty'));
      } else {
        _insertPicture(picture);
        await _followInput();
      }
    } on PictureTooLarge {
      _pictureTooLarge();
    }
    _repaint();
  }

  void _pictureTooLarge() =>
      note(tr('image_large', {'limit': sizeLabel(maxAttachedImage)}));

  void _insertPicture(Attachment picture) {
    _pruneImages();
    if (_draftImages.length >= maxAttachments) {
      note(tr('image_count', {'count': maxAttachments}));
      return;
    }
    final mark = tr('image_mark', {
      'number': ++_imageNumber,
      'name': disclose(picture.name),
    });
    _draftImages[mark] = picture;
    final before = input.before;
    if (before.isNotEmpty && !RegExp(r'\s$').hasMatch(before)) {
      input.before += ' ';
    }
    input.before += mark;
    if (input.after.isNotEmpty && !input.after.startsWith(RegExp(r'\s'))) {
      input.before += ' ';
    }
    _recallAt = null;
    _paste = null;
  }

  void _pruneImages() =>
      _draftImages.removeWhere((mark, _) => !input.text.contains(mark));

  bool _eraseImage({required bool back}) {
    final text = input.text;
    final cursor = input.before.length;
    for (final mark in _draftImages.keys.toList()) {
      final from = text.indexOf(mark);
      if (from < 0) continue;
      final to = from + mark.length;
      if (back
          ? cursor > from && cursor <= to
          : cursor >= from && cursor < to) {
        input.before = text.substring(0, from);
        input.after = text.substring(to);
        _draftImages.remove(mark);
        return true;
      }
    }
    return false;
  }

  Future<({String text, List<AcpAttachment> blocks})> _imagePrompt(
    String text,
    Map<String, Attachment> pictures,
  ) async {
    if (pictures.isEmpty) return (text: text, blocks: const <AcpAttachment>[]);
    if (!takesImages) {
      note(tr('no_images'));
      for (final mark in pictures.keys) {
        text = text.replaceAll(mark, '');
      }
      return (text: text.trimRight(), blocks: const <AcpAttachment>[]);
    }
    const takes = PromptTakes(images: true, files: false);
    final blocks = <AcpAttachment>[];
    final marks = pictures.keys.toList()
      ..sort((a, b) => text.indexOf(a).compareTo(text.indexOf(b)));
    for (final mark in marks) {
      final picture = pictures[mark]!;
      blocks.add(
        await toAcp(
          picture,
          takes,
          embedLimit: maxAttachedImage,
          read: readLocalFile,
        ),
      );
      if (picture.path case final path?) {
        _imagePaths[mark] = path;
      } else {
        _clipboardHistory[mark] = picture;
        if (_clipboardHistory.length > maxAttachments) {
          _clipboardHistory.remove(_clipboardHistory.keys.first);
        }
      }
    }
    return (text: text, blocks: blocks);
  }

  Future<void> _restoreImages(String text) async {
    final marks = RegExp(r'\[(?:image|imagen) \d+: [^\n]*?\]');
    for (final match in marks.allMatches(text)) {
      final mark = match[0]!;
      var picture = _clipboardHistory[mark];
      final path = _imagePaths[mark];
      if (picture == null && path != null) {
        try {
          picture = await pictureAtPath(path);
        } on PictureTooLarge {
          // The original image cannot be recalled.
        }
      }
      if (picture == null) {
        input.before = input.before.replaceFirst(mark, '');
      } else {
        _draftImages[mark] = picture;
      }
    }
  }

  final input = InputLine(prompt: '› ');

  /// A multi-line paste, shown as one counted line until the draft changes.
  String? _paste;

  /// Where [Up] and [Down] are among this conversation's own messages. Null is the draft.
  int? _recallAt;
  String _recallDraft = '';
  PermissionQuestion? _question;
  _Changes? _permissionChanges;
  _Changes? _lastToolChanges;
  bool _permissionDiffWritten = false;

  bool _showChanges() {
    final change = _question == null ? _lastToolChanges : _permissionChanges;
    if (change == null) return false;
    if (_question != null && change.preview(size.columns).whole) return false;
    _said.addAll(change.whole(size.columns));
    _repaint();
    return true;
  }

  Line _diffHint() => [Span(_hint('show_changes'))];
  Choice _choice = Choice(const []);
  final _offers = CompletionList<String>();
  final _numberedOffers = NumberedList<String>(const [], again: '');
  PickList<String>? _picking;
  bool _pickingHandoff = false;
  InputLine? _handoffPrompt;
  NumberedList<String>? _numberedPick;
  Future<void> Function(String value)? _picked;
  String _pickTitle = '';
  String? _fileToken;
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

  List<Line>? _historyPage;
  var _historyEnd = 0;

  void _pageHistory({required bool back}) {
    final page = (size.rows - 3).clamp(1, size.rows);
    if (_historyPage == null) {
      if (!back || session.messages.isEmpty) return;
      _historyPage = [
        for (final message in session.messages) ..._message(message),
      ];
      _historyEnd = _historyPage!.length;
    } else if (back) {
      final length = _historyPage!.length;
      _historyEnd = (_historyEnd - page).clamp(page.clamp(1, length), length);
    } else {
      _historyEnd += page;
      if (_historyEnd >= _historyPage!.length) _historyPage = null;
    }
    _repaint();
  }

  List<Line> _historyLines(List<Line> history) {
    final page = (size.rows - 3).clamp(1, size.rows);
    final end = _historyEnd;
    final first = (end - page).clamp(0, end);
    return [
      for (final line in history.getRange(first, end))
        [Span(oneRow(line.map((span) => span.text).join(), size.columns))],
      [
        Span(
          oneRow(
            tr('history_page', {'first': first + 1, 'last': end}),
            size.columns,
          ),
        ),
      ],
    ];
  }

  /// A line of ours, such as a permission that was answered in another window.
  void note(String text) {
    _said.add([Span(disclose(text))]);
    _repaint();
  }

  Iterable<Line> _message(ChatMessage m, {bool wrap = false}) sync* {
    if (m.tool case final tool?) {
      yield [
        Span(
          oneRow('${_tool[tool.status]} ${tool.title}', size.columns),
          Style.bold,
        ),
      ];
    } else if (m.role == MessageRole.agent) {
      yield* markdown(m.text, columns: wrap ? size.columns : null);
    } else {
      final line = [
        if (m.role == MessageRole.user) const Span('› ', Style.bold),
        Span(m.text),
      ];
      if (wrap) {
        yield* wrapProse(line, size.columns);
      } else {
        yield line;
      }
    }
  }

  Iterable<Line> _prompt(PermissionQuestion q) sync* {
    yield [Span(oneRow(_permissionTitle(q), size.columns), Style.bold)];
    yield* _choice.lines();
    yield [Span(_hint(_choice.selected == null ? 'choose' : 'confirm'))];
  }

  String _permissionTitle(PermissionQuestion question) {
    final title = disclose(question.title);
    final child = subagents.questionTask(question);
    return child == null
        ? title
        : "${tr('children.permission', {'child': disclose(child)})} · $title";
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
    final now = DateTime.now();
    subagents.sync(now);
    final tasks = subagents.tasks;
    if (!plain && tasks.live.isNotEmpty) {
      _childClock ??= Timer.periodic(
        const Duration(seconds: 1),
        (_) => _repaint(),
      );
    } else {
      _childClock?.cancel();
      _childClock = null;
    }
    final children = subagents.rows(messages);
    _finishedChildren.removeWhere((id) => tasks[id] == null);
    if (plain) fixed.addAll(subagents.plainRows(now));
    bool childRows(Iterable<ChildView> rows, {required bool held}) {
      var pending = held;
      if (plain) return pending;
      for (final child in rows) {
        if (_finishedChildren.contains(child.id)) continue;
        final row = [Span(oneRow(subagents.label(child, now), size.columns))];
        pending = pending || child.live;
        if (pending) {
          live.add(row);
        } else {
          fixed.add(row);
          _finishedChildren.add(child.id);
        }
      }
      return pending;
    }

    final start = _last == null ? 0 : messages.lastIndexOf(_last!) + 1;
    // Only the contiguous, settled prefix can move into history.
    if (_stream != null &&
        (start == messages.length || messages[start] != _stream)) {
      _stream = null;
      _committed = 0;
    }
    var blocked = false;
    for (final m in messages.take(start)) {
      blocked = childRows(children.remove(m) ?? const [], held: blocked);
    }
    blocked = childRows(children.remove(null) ?? const [], held: blocked);
    for (final m in messages.skip(start)) {
      final rows = children.remove(m) ?? const <ChildView>[];
      final tool = m.tool;
      if (rows.isNotEmpty &&
          tool != null &&
          (isDelegationCall(tool) || tasks.nativeOf(tool.id) != null)) {
        blocked = childRows(rows, held: blocked);
        if (!blocked) _last = m;
        continue;
      }
      if (blocked) {
        if (identical(m, _stream)) {
          live.addAll(
            markdown(m.text.substring(_committed.clamp(0, m.text.length))),
          );
        } else {
          live.addAll(_message(m));
        }
        childRows(rows, held: true);
        continue;
      }
      final running = active != null && m.turn == active.id;
      final status = m.tool?.status;
      if (running &&
          (status == ToolStatus.pending || status == ToolStatus.running)) {
        blocked = true;
        live.addAll(_message(m));
        childRows(rows, held: true);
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
              columns: plain ? null : size.columns,
            ),
          );
          _committed = end;
        }
        if (running && identical(m, messages.last)) {
          if (end < text.length) live.addAll(markdown(text.substring(end)));
          blocked = true;
          childRows(rows, held: true);
          continue;
        }
        _stream = null;
        _committed = 0;
      } else {
        fixed.addAll(_message(m, wrap: !plain));
        if (m.tool case final tool?) {
          final edits = tool.blocks.whereType<ToolChange>();
          if (edits.isNotEmpty) {
            final changes = _Changes(edits);
            final preview = changes.preview(size.columns);
            fixed.addAll(preview.lines);
            if (!preview.whole) {
              _lastToolChanges = changes;
              fixed.add(_diffHint());
            }
          }
        }
      }
      _last = m;
      blocked = childRows(rows, held: blocked);
    }
    childRows(children.values.expand((rows) => rows), held: blocked);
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
    if (usagePanel case final usage?) {
      fixed.addAll(usage.takePlain());
    }
    final pending = session.pendingPermissions.firstOrNull;
    if (_question != pending) {
      final changes = _permissionChanges;
      if (!_permissionDiffWritten && changes != null) {
        fixed.addAll(changes.preview(size.columns).lines);
        if (_question!.changesLeftOut > 0) {
          fixed.add([
            Span(tr('left_out', {'count': _question!.changesLeftOut})),
          ]);
        }
      }
      _permissionDiffWritten = false;
      _permissionChanges = pending == null || pending.changes.isEmpty
          ? null
          : _Changes(pending.changes);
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
          Span(' · ' + _permissionTitle(pending)),
        ]);
        if (pending.detail case final detail?) {
          fixed.addAll(_barred(detail));
        }
        if (pending.reason case final reason?) {
          fixed.addAll(_barred(reason));
        }
      }
    }
    if (_pickingHandoff) {
      _addPick(fixed, live);
    } else if (_handoffPrompt case final command?) {
      live.addAll(command.lines());
    } else if (pending != null) {
      final preview = _permissionChanges?.preview(size.columns);
      final rows = [
        ..._prompt(pending),
        if (preview != null && !preview.whole) _diffHint(),
      ];
      final diff = [
        ...?preview?.lines,
        if (pending.changesLeftOut > 0)
          [
            Span(tr('left_out', {'count': pending.changesLeftOut})),
          ],
      ];
      if (!_permissionDiffWritten) {
        if (plain || rowsOf([...diff, ...rows], size.columns) > size.rows) {
          fixed.addAll(diff);
          _permissionDiffWritten = true;
        } else {
          live.addAll(diff);
        }
      }
      _fits = rowsOf(rows, size.columns) <= size.rows;
      if (_fits) {
        live.addAll(rows);
      } else {
        live.add([Span(oneRow(_hint('small'), size.columns))]);
      }
    } else if (_roleAsk case final roleAsk?) {
      final heading = tr('role.ask', {
        'from': disclose(roleAsk.fromLabel),
        'to': disclose(roleAsk.toLabel),
      });
      if (!roleAsk.written) {
        roleAsk.written = true;
        fixed.add([Span(tr('role.label'), Style.bold), Span(' · $heading')]);
        if (roleAsk.ask.left case final reason? when reason.isNotEmpty) {
          fixed.addAll(_barred(reason));
        }
      }
      if (plain) {
        fixed.addAll(_roleAskPlain!.unwritten());
      } else {
        final rows = <Line>[
          [Span(oneRow(heading, size.columns), Style.bold)],
          ..._roleAskChoice.lines(),
          [Span(_hint(_roleAskChoice.selected == null ? 'choose' : 'confirm'))],
        ];
        _fits = rowsOf(rows, size.columns) <= size.rows;
        if (_fits) {
          live.addAll(rows);
        } else {
          live.add([Span(oneRow(_hint('small'), size.columns))]);
        }
      }
    } else if (session.pendingQuestions.isNotEmpty) {
      live.add([Span(_hint('question'))]);
    } else if (subagents.open) {
      live.clear();
      subagents.draw(live, size, now, _message);
      live.addAll(statusLine(_statusParts(), columns: size.columns));
    } else if (forYou case final view? when view.open) {
      view.draw(fixed, live, size);
      live.addAll(statusLine(_statusParts(), columns: size.columns));
    } else if (usagePanel case final view? when view.open) {
      view.draw(fixed, live, size);
      live.addAll(statusLine(_statusParts(), columns: size.columns));
    } else if (accountsPanel case final view? when view.open) {
      view.draw(fixed, live, size);
      live.addAll(statusLine(_statusParts(), columns: size.columns));
    } else if (rolesPanel case final view? when view.open) {
      view.draw(fixed, live, size);
      live.addAll(statusLine(_statusParts(), columns: size.columns));
    } else if (_picking != null) {
      _addPick(fixed, live);
    } else {
      live.add([
        Span(
          _hint(
            active == null
                ? 'ready'
                : active == _stopping
                ? 'stopping'
                : 'working',
          ),
        ),
      ]);
      _syncOffers();
      if (plain) {
        fixed.addAll(_numberedOffers.unwritten());
      } else {
        live.addAll(_offers.lines(columns: size.columns));
      }
      live.addAll(_inputLines());
      live.addAll(statusLine(_statusParts(), columns: size.columns));
    }
    _watch(fixed);
    final page = _historyPage;
    paint(fixed, page == null ? live : _historyLines(page));
  }

  String? _tokenText() => _completion.firstMatch(input.before)?.group(1);

  void _syncOffers() {
    final token = _tokenText();
    if (token == null) {
      _clearOffers();
    } else if (token.startsWith('/')) {
      _fileToken = null;
      _takeCommands();
    } else if (_fileToken != token) {
      _setOffers(token, const []);
    }
  }

  void _takeCommands() {
    final token = _tokenText();
    if (token == null || !token.startsWith('/')) return;
    final prefix = token.substring(1).toLowerCase();
    final agent = [
      for (final command in session.commands)
        if (!_reserved(command.name.toLowerCase()) &&
            command.name.toLowerCase().startsWith(prefix))
          command,
    ];
    final own = [
      for (final command in _owns())
        if (!_agentOwns(command.name) &&
            command.name.toLowerCase().startsWith(prefix))
          command,
    ];
    _setOffers(token, [
      for (final command in agent)
        PickItem(
          '/${command.name} ',
          label: '/${disclose(command.name)}',
          detail: [
            if (command.hint case final hint? when hint.trim().isNotEmpty)
              disclose(hint.trim()),
            if (command.description.trim().isNotEmpty)
              disclose(command.description.trim()),
          ].join(' · '),
        ),
      for (final command in own)
        PickItem(
          '/${command.name} ',
          label: '/${command.name}',
          detail: command.option == null
              ? tr(command.words)
              : disclose(command.option!.label),
        ),
    ]);
  }

  bool _reserved(String name) =>
      name == 'keys' ||
      name == 'subagents' ||
      onSessions != null && (name == 'sessions' || name == 'close');

  bool _agentOwns(String name) =>
      !_reserved(name) &&
      session.commands.any(
        (command) => command.name.toLowerCase() == name.toLowerCase(),
      );

  List<_Own> _owns() {
    final owns = <_Own>[];
    final seen = <String>{'keys'};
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
      ..add(const _Own('keys', 'cmd_keys'))
      ..add(const _Own('new', 'cmd_new'))
      ..add(const _Own('resume', 'cmd_resume'))
      ..add(const _Own('sessions', 'cmd_sessions'))
      ..add(const _Own('close', 'cmd_close'))
      ..add(const _Own('open', 'cmd_open'))
      ..add(const _Own('subagents', 'children.title'))
      ..add(const _Own('foryou', 'asks.title'))
      ..add(const _Own('usage', 'cmd_usage'))
      ..add(const _Own('accounts', 'cmd_accounts'))
      ..add(const _Own('roles', 'cmd_roles'))
      ..add(const _Own('copy', 'cmd_copy'));
    return owns;
  }

  void _addPick(List<Line> fixed, List<Line> live) {
    if (plain) {
      fixed.addAll(_numberedPick!.unwritten());
      return;
    }
    final rows = size.rows > 4 ? size.rows - 2 : 3;
    live.add([Span(_pickTitle, Style.bold)]);
    live.addAll(_picking!.lines(columns: size.columns, rows: rows));
  }

  void _openPick(
    String title,
    List<PickItem<String>> items,
    Future<void> Function(String value) onPick, {
    bool handoff = false,
  }) {
    _pickTitle = title;
    _picking = PickList(items);
    _numberedPick = NumberedList(items, again: tr('pick_again'));
    if (plain) note(title);
    _picked = onPick;
    _pickingHandoff = handoff;
    if (!handoff) input.clear();
    _clearOffers();
  }

  void _closePick() {
    _pickingHandoff = false;
    _picking = null;
    _numberedPick = null;
    _picked = null;
    _pickTitle = '';
  }

  Future<void> _pressPick(Stroke stroke) async {
    final value =
        (plain ? _numberedPick?.press(stroke) : _picking?.press(stroke))?.value;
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

  Future<void> _submit(String prompt, Map<String, Attachment> pictures) async {
    final slash = _slash(prompt);
    if (pictures.isEmpty && slash != null && !_agentOwns(slash.$1)) {
      final own = _owns()
          .where((command) => command.name.toLowerCase() == slash.$1)
          .firstOrNull;
      if (own != null) {
        await _runOwn(own, slash.$2);
        _repaint();
        return;
      }
    }
    final (:text, :blocks) = await _imagePrompt(prompt, pictures);
    await session.send(
      text,
      attachments: blocks,
      origin: blocks.isEmpty ? null : pictures,
    );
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
      case 'keys':
        _listKeys();
      case 'new':
        final open = onNew;
        if (open == null) {
          note(tr('host_only'));
          return;
        }
        await open();
      case 'resume':
        await _resume(rest);
      case 'sessions':
        final list = onSessions;
        if (list == null) {
          note(tr('host_only'));
          return;
        }
        list();
      case 'close':
        final close = onClose;
        if (close == null) {
          note(tr('host_only'));
          return;
        }
        await close();
      case 'open':
        await _openElsewhere();
      case 'subagents':
        final now = DateTime.now();
        if (plain && rest.isNotEmpty) {
          await subagents.readNumber(rest, _said, now, _message);
        } else {
          subagents.show(_said, now, plain: plain);
        }
      case 'foryou':
        final view = forYou;
        if (view == null) {
          note(tr('host_only'));
          return;
        }
        await _holdDraft(() async {
          if (await view.show() case final why?) note(why);
        });
      case 'usage':
        final view = usagePanel;
        if (view == null) {
          note(tr('host_only'));
          return;
        }
        await _holdDraft(view.show);
      case 'accounts':
        final view = accountsPanel;
        if (view == null) {
          note(tr('host_only'));
          return;
        }
        await _holdDraft(() async {
          if (await view.show() case final why?) note(why);
        });
      case 'roles':
        final view = rolesPanel;
        if (view == null) {
          note(tr('host_only'));
          return;
        }
        await _holdDraft(() async {
          if (await view.show() case final why?) note(why);
        });
      case 'copy':
        _copy(rest);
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

  void _copy(String rest) {
    if (plain) {
      note(tr('copy_plain'));
      return;
    }
    final mode = rest.toLowerCase();
    if (mode.isNotEmpty && mode != 'code') {
      note(tr('copy_usage'));
      return;
    }
    final reply = _lastReply();
    if (reply == null) {
      note(tr('copy_empty'));
      return;
    }
    final codeOnly = mode == 'code';
    final text = codeOnly ? _lastCodeBlock(reply) : reply;
    if (text == null) {
      note(tr('copy_no_code'));
      return;
    }
    final encoded = base64Encode(utf8.encode(text));
    if (osc?.call('52;c;$encoded') != true) {
      note(tr('copy_plain'));
      return;
    }
    final count = _lineCount(text);
    final key = codeOnly
        ? (count == 1 ? 'copy_code_one' : 'copy_code_many')
        : (count == 1 ? 'copy_reply_one' : 'copy_reply_many');
    note(tr(key, {'count': count}));
  }

  String? _lastReply() {
    for (var i = session.messages.length - 1; i >= 0; i--) {
      final message = session.messages[i];
      if (message.role == MessageRole.agent &&
          message.tool == null &&
          message.text.trim().isNotEmpty) {
        return message.text;
      }
    }
    return null;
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

  Future<void> _openElsewhere() async {
    final load = handoff;
    if (load == null) {
      note(tr('host_only'));
      return;
    }
    try {
      final targets = await load();
      final sharedProblem = targets.shared ? null : tr('open_unshared');
      final desktopProblem = targets.desktopProblem ?? sharedProblem;
      final webProblem = targets.web == null
          ? tr('open_no_web')
          : sharedProblem;
      if (session.queue.isNotEmpty) note(tr('open_queue'));
      if (targets.shared) {
        if (targets.web case final web?) {
          note(tr('open_address', {'url': web}));
        }
        for (final phone in targets.phone) {
          note(tr('open_phone', {'url': phone}));
        }
      }
      _openPick(
        tr('cmd_open'),
        [
          PickItem(
            'desktop',
            label: tr('open_desktop'),
            detail: desktopProblem ?? '',
          ),
          PickItem('web', label: tr('open_web'), detail: webProblem ?? ''),
        ],
        (choice) async {
          final problem = choice == 'desktop' ? desktopProblem : webProblem;
          if (problem != null) {
            note(problem);
            return;
          }
          try {
            if (choice == 'desktop') {
              await targets.startDesktop();
            } else {
              await targets.startBrowser(targets.web!);
            }
          } on Object catch (error) {
            _handoffError(error);
          }
        },
        handoff: true,
      );
    } on Object catch (error) {
      _handoffError(error);
    }
  }

  void _handoffError(Object error) =>
      note(tr('open_failed', {'why': oneRow(error.toString(), 240)}));

  void _listKeys() {
    if (plain) note(tr('keys_plain'));
    for (final spec in keys.specs) {
      final chord = keys.keys(spec.id);
      final id = keys.configurable(spec.id) ? '  [${spec.id}]' : '';
      note('${chord.isEmpty ? tr('key_unbound') : chord}  ${tr(spec.what)}$id');
    }
  }

  void _help() {
    _listKeys();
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
    _syncOffers();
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
    _fileToken = token;
    _setOffers(token, [
      for (final path in shown)
        PickItem(
          path.endsWith('/') ? '@$path' : '@$path ',
          label: disclose(path),
        ),
    ], found.length - shown.length);
  }

  void _setOffers(String? token, List<PickItem<String>> items, [int more = 0]) {
    if (plain) {
      _numberedOffers.items = items;
    } else {
      _offers.offer(token, items, more);
    }
  }

  void _clearOffers() {
    _fileGen++;
    _fileToken = null;
    _setOffers(null, const []);
  }

  Iterable<StatusPart> _statusParts() sync* {
    final model = optionIn(session.options, OptionRole.model);
    final mode = optionIn(session.options, OptionRole.mode);
    if (model != null) {
      yield StatusPart(disclose(_currentLabel(OptionRole.model, model)));
    }
    if (mode != null) {
      yield StatusPart(disclose(_currentLabel(OptionRole.mode, mode)));
    }
    if (_lowAllowance() case final low?) yield StatusPart(low);
    if (_contextLeft() case final ctx?) yield StatusPart(ctx);
    if (forYou?.count case final count? when count > 0) {
      yield StatusPart(tr('asks.count', {'n': count}));
    }
    final working = subagents.tree.views
        .where(
          (child) =>
              child.live && !child.asking && !child.phase.waitingOnPerson,
        )
        .length;
    if (working > 0) {
      yield StatusPart(
        tr('children.working.${working == 1 ? 'one' : 'many'}', {'n': working}),
      );
    }
  }

  String _currentLabel(OptionRole role, ConfigOption option) {
    for (final one in option.choices) {
      if (one.value == option.current) return choiceLabel(role, one);
    }
    return option.current;
  }

  UsageReport? _effectiveUsageReport() {
    final sessionReport = session.usageReport;
    final hostReport = accountUsage;
    if (sessionReport == null) return hostReport;
    if (hostReport == null) return sessionReport;
    return hostReport.observedAt > sessionReport.observedAt
        ? hostReport
        : sessionReport;
  }

  /// Names what is left of the tightest limit of the conversation's account once it is low by the app's warning rule; null otherwise.
  String? _lowAllowance() {
    final report = _effectiveUsageReport();
    if (report == null) return null;
    final model = optionIn(session.options, OptionRole.model)?.current;
    final nowSec = clock().millisecondsSinceEpoch ~/ 1000;
    final bucket = lowAllowanceBucket(
      report,
      nowSec,
      model: model,
      warnPermille: warnPermille,
    );
    if (bucket == null) return null;
    if (bucket.isExhausted || (bucket.fractionPermille ?? 0) >= 1000) {
      return tr('usage_status_exhausted', {'name': disclose(bucket.name)});
    }
    final left = percentLeftOf(1000 - bucket.fractionPermille!);
    return tr('usage_status_low', {'name': disclose(bucket.name), 'n': left});
  }

  /// What is left of the context window, when reported.
  String? _contextLeft() {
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
    final given = session.steering;
    if (waiting.isEmpty && given.isEmpty && held == null) {
      _queueWrote = null;
      return;
    }
    final lines = <Line>[
      for (final message in given)
        [
          Span(
            oneRow(
              tr('on_its_way', {'text': disclose(message.text)}),
              size.columns,
            ),
          ),
        ],
      if (waiting.isNotEmpty) [Span(tr('waiting'), Style.bold)],
      for (var i = 0; i < waiting.length; i++)
        [Span('${i + 1}  ${oneRow(disclose(waiting[i].text), size.columns)}')],
      if (held != null) [Span(_heldWord(held))],
    ];
    if (plain) {
      final signature =
          '${[...given, null, ...waiting].map((message) => message == null ? '|' : '${message.text.length}:${message.text}').join('\u0001')}|$held';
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
    _pruneImages();
    if (text.trim().isEmpty) return;
    if (session.currentTurn?.isRunning != true) {
      note(tr('cannot_steer'));
      return;
    }
    final pictures = Map<String, Attachment>.of(_draftImages);
    _draftImages.clear();
    input.clear();
    try {
      final prompt = await _imagePrompt(text, pictures);
      await session.steer(
        prompt.text,
        attachments: prompt.blocks,
        origin: prompt.blocks.isEmpty ? null : pictures,
      );
    } on Object {
      input.before = text;
      input.after = '';
      _draftImages.addAll(pictures);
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
  Future<void> _walk(bool down) async {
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
      await _older();
      return;
    }
    await _newer();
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

  Future<void> _older() async {
    final said = _ownMessages();
    if (said.isEmpty) return;
    if (_recallAt == null) {
      _recallDraft = input.text;
      _pruneImages();
      _recallImages = Map.of(_draftImages);
      _recallAt = said.length;
    }
    if (_recallAt == 0) return;
    _recallAt = _recallAt! - 1;
    final text = said[_recallAt!];
    _showRecalled(text);
    _draftImages.clear();
    await _restoreImages(text);
  }

  Future<void> _newer() async {
    final at = _recallAt;
    if (at == null) return;
    final said = _ownMessages();
    final next = at + 1;
    if (next >= said.length) {
      _recallAt = null;
      _showRecalled(_recallDraft);
      _draftImages
        ..clear()
        ..addAll(_recallImages);
      _recallImages = const {};
      return;
    }
    _recallAt = next;
    final text = said[next];
    _showRecalled(text);
    _draftImages.clear();
    await _restoreImages(text);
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
    _draftImages.clear();
    if (last.origin case final Map<String, Attachment> images) {
      _draftImages.addAll(images);
    }
    input.before = text;
    input.after = '';
  }

  void _repaint() {
    final paint = _paint;
    if (paint != null) render(paint);
  }

  /// Whether [stroke] ends the program: with nothing written, or with Ctrl+C again where the agent did not stop. A held key is not again.
  bool exits(Stroke stroke) {
    final id = keys.idOf(stroke, plain: plain);
    if (id == 'interrupt' &&
        (_showingForYou ||
            _showingChildren ||
            _showingUsage ||
            _showingAccounts ||
            _showingRoles ||
            _showingRoleAsk)) {
      return false;
    }
    final turn = session.currentTurn;
    if (id == 'interrupt' && turn != null) {
      return turn == _stopping && _asked.elapsedMilliseconds >= 500;
    }
    return input.text.isEmpty && (id == 'exit' || id == 'interrupt');
  }

  bool get _showingForYou =>
      forYou?.open == true &&
      session.pendingPermissions.isEmpty &&
      _roleAsk == null &&
      session.pendingQuestions.isEmpty;

  bool get _showingUsage =>
      usagePanel?.open == true &&
      session.pendingPermissions.isEmpty &&
      _roleAsk == null &&
      session.pendingQuestions.isEmpty;

  bool get _showingAccounts =>
      accountsPanel?.open == true &&
      session.pendingPermissions.isEmpty &&
      _roleAsk == null &&
      session.pendingQuestions.isEmpty;

  bool get _showingRoles =>
      rolesPanel?.open == true &&
      session.pendingPermissions.isEmpty &&
      _roleAsk == null &&
      session.pendingQuestions.isEmpty;

  bool get _showingRoleAsk =>
      _roleAsk != null && session.pendingPermissions.isEmpty;

  bool get _showingChildren =>
      subagents.open && !session.needsYou && _roleAsk == null;

  Future<void> press(Stroke stroke) async {
    if (stroke.focus case final focus?) {
      inFront = focus;
      _repaint();
      return;
    }
    while (_draftWork != null) {
      await _draftWork;
    }
    final id = keys.idOf(stroke, plain: plain);
    final pieceStroke = keys.forPiece(stroke, id);
    if (_handoffPrompt != null ||
        (session.needsYou &&
            handoff != null &&
            !_agentOwns('open') &&
            stroke.chord == null &&
            !stroke.pasted &&
            stroke.text.isNotEmpty &&
            '/open'.startsWith(stroke.text))) {
      if (id == 'interrupt' || id == 'stop_turn_esc') {
        _handoffPrompt = null;
      } else if (pieceStroke != null) {
        final command = _handoffPrompt ??= InputLine(prompt: '› ');
        final submitted = command.press(pieceStroke);
        if (submitted != null) {
          _handoffPrompt = null;
          if (submitted.trim() == '/open') await _openElsewhere();
        } else if (command.text.isEmpty || !'/open'.startsWith(command.text)) {
          _handoffPrompt = null;
        }
      }
      _repaint();
      return;
    }
    if (_showingChildren) {
      if (id == 'stop_turn_esc' ||
          id == 'interrupt' ||
          stroke.chord?.key == 'Esc') {
        subagents.back();
      } else if (pieceStroke != null) {
        await _holdDraft(() => subagents.press(pieceStroke, _said));
      }
      _repaint();
      return;
    }
    if (_showingForYou) {
      final view = forYou!;
      if (id == 'stop_turn_esc' ||
          id == 'interrupt' ||
          stroke.chord?.key == 'Esc') {
        view.back();
      } else if (pieceStroke != null) {
        await _holdDraft(() => view.press(pieceStroke));
      }
      _repaint();
      return;
    }
    if (_showingUsage) {
      final view = usagePanel!;
      if (id == 'stop_turn_esc' ||
          id == 'interrupt' ||
          stroke.chord?.key == 'Esc') {
        view.back();
      } else if (pieceStroke != null) {
        await _holdDraft(() => view.press(pieceStroke));
      }
      _repaint();
      return;
    }
    if (_showingAccounts) {
      final view = accountsPanel!;
      if (id == 'stop_turn_esc' ||
          id == 'interrupt' ||
          stroke.chord?.key == 'Esc') {
        view.back();
      } else if (pieceStroke != null) {
        await _holdDraft(() => view.press(pieceStroke));
      }
      _repaint();
      return;
    }
    if (_showingRoles) {
      final view = rolesPanel!;
      if (id == 'stop_turn_esc' ||
          id == 'interrupt' ||
          stroke.chord?.key == 'Esc') {
        view.back();
      } else if (pieceStroke != null) {
        await _holdDraft(() => view.press(pieceStroke));
      }
      _repaint();
      return;
    }
    if (_showingRoleAsk) {
      final roleAsk = _roleAsk!;
      if (id == 'stop_turn_esc' ||
          id == 'interrupt' ||
          stroke.chord?.key == 'Esc') {
        _roleAsk = null;
        _roleAskPlain = null;
        roleAsk.onDismiss?.call();
        _repaint();
        return;
      }
      if (plain) {
        final answer = pieceStroke == null
            ? null
            : _roleAskPlain?.press(pieceStroke)?.value;
        if (answer != null && identical(_roleAsk, roleAsk)) {
          _roleAsk = null;
          _roleAskPlain = null;
          if (answer == 0) {
            await roleAsk.onContinue();
          } else {
            roleAsk.onDismiss?.call();
          }
        }
        _repaint();
        return;
      }
      if (!_fits) return;
      if (_roleAskQuiet.elapsedMilliseconds < 700) {
        _roleAskQuiet.reset();
        if (pieceStroke != null) input.press(pieceStroke, confirm: false);
        _repaint();
        return;
      }
      if (stroke.pasted) return;
      final answer = pieceStroke == null
          ? null
          : _roleAskChoice.press(pieceStroke);
      if (answer != null && identical(_roleAsk, roleAsk)) {
        _roleAsk = null;
        _roleAskPlain = null;
        if (answer == 0) {
          await roleAsk.onContinue();
        } else {
          roleAsk.onDismiss?.call();
        }
      }
      _repaint();
      return;
    }
    if (pieceStroke != null &&
        !plain &&
        _picking == null &&
        _question == null &&
        session.pendingQuestions.isEmpty) {
      _syncOffers();
      final (:used, :accepted) = _offers.press(pieceStroke);
      final match = _completion.firstMatch(input.before);
      if (accepted != null && match != null) {
        input.replaceFrom(match.end - match.group(1)!.length, accepted.value);
        _clearOffers();
        await _followInput();
      }
      if (used) {
        _repaint();
        return;
      }
    }
    if (id == 'show_changes' && _showChanges()) return;
    if (_picking != null && (_pickingHandoff || !session.needsYou)) {
      if (id == 'stop_turn_esc' || id == 'interrupt') {
        _closePick();
        _repaint();
        return;
      }
      if (pieceStroke != null) await _pressPick(pieceStroke);
      return;
    }
    if (!plain &&
        onSessions != null &&
        (id == 'PageUp' || id == 'PageDown') &&
        (_historyPage != null || !session.needsYou)) {
      _pageHistory(back: id == 'PageUp');
      return;
    }
    if (_historyPage != null) {
      _historyPage = null;
      _repaint();
      if (id == 'stop_turn_esc' || id == 'enter') return;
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
        _draftImages.clear();
        _repaint();
      }
      return;
    }
    if (_question case final q?) {
      if (!_fits) return;
      if (_quiet.elapsedMilliseconds < 700) {
        _quiet.reset();
        // Enter would send. The draft keeps it as a new line until the question takes keys.
        if (pieceStroke != null) input.press(pieceStroke, confirm: false);
        _repaint();
        return;
      }
      final answer = pieceStroke == null ? null : _choice.press(pieceStroke);
      if (answer != null &&
          identical(q, session.pendingPermissions.firstOrNull)) {
        session.choosePermission(q.options[answer]);
      }
      _repaint();
    } else if (session.pendingQuestions.isEmpty) {
      if (id == 'paste_file') {
        await _holdDraft(_clipboardImage);
        return;
      }
      if (id == 'editor') {
        await _holdDraft(_edit);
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
        await _holdDraft(() => _pasteIntoDraft(stroke.text));
        return;
      }

      if (id == 'recall_prompt' || id == 'next_prompt') {
        await _holdDraft(() => _walk(id == 'next_prompt'));
        await _followInput();
        _repaint();
        return;
      }
      if ((id == 'erase' || id == 'delete') &&
          _eraseImage(back: id == 'erase')) {
        _recallAt = null;
        await _followInput();
        _repaint();
        return;
      }
      if (pieceStroke == null) return;
      _pruneImages();
      final prompt = input.press(pieceStroke);
      _recallAt = null;
      if (_paste != null && input.text != _paste) _paste = null;
      if (prompt != null) {
        _clearOffers();
        _repaint();
        final pictures = Map<String, Attachment>.of(_draftImages);
        _draftImages.clear();
        _recallImages = const {};
        await _submit(prompt, pictures);
        return;
      }
      _pruneImages();
      await _followInput();
      _repaint();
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
