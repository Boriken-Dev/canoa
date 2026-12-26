import 'dart:io';
import 'package:characters/characters.dart';
import 'package:coqui_acp_chat/coqui_acp_chat.dart' hide Choice;
import 'keys.dart';
import 'renderer.dart';

const words = {
  'usage': (
    'Usage: canoa_tui PROGRAM [ARG ...]',
    'Uso: canoa_tui PROGRAMA [ARG ...]',
  ),
  'connecting': ('Connecting…', 'Conectando…'),
  'ready': (
    'Enter to send · Alt+Enter for a new line · Ctrl+D to exit',
    'Intro para enviar · Alt+Intro para otra línea · Ctrl+D para salir',
  ),
  'working': ('Working… Esc to stop', 'En curso… Esc para detener'),
  'stopped': ('Stopped', 'Se detuvo'),
  'failed': ('The agent could not finish', 'El agente no pudo terminar'),
  'closed': ('The agent disconnected', 'El agente se desconectó'),
  'error': (
    'Could not talk to the agent',
    'No se pudo comunicar con el agente',
  ),
  'plan': ('Plan', 'Plan'),
  'permission': ('Permission', 'Permiso'),
  'choose': (
    'Choose a number, then Enter · Esc to stop',
    'Elige un número y pulsa Intro · Esc para detener',
  ),
  'confirm': (
    'Enter to confirm · Esc to stop',
    'Intro para confirmar · Esc para detener',
  ),
  'allow_once': ('Allow once', 'Permitir una vez'),
  'allow_always': ('Always allow', 'Permitir siempre'),
  'reject_once': ('Reject once', 'Rechazar una vez'),
  'reject_always': ('Always reject', 'Rechazar siempre'),
  'question': (
    'This agent needs a form. Press Esc to stop.',
    'El agente necesita un formulario. Pulsa Esc para detener.',
  ),
};
final _spanish = Platform.localeName.toLowerCase().startsWith('es');
String tr(String key) {
  final pair = words[key]!;
  return _spanish ? pair.$2 : pair.$1;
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

class Conversation {
  Conversation(this.session, this.screen);
  final ChatSession session;
  final Renderer screen;
  final composer = Composer();
  PermissionQuestion? _question;
  Choice _choice = Choice();
  ChatMessage? _last;
  ChatTurn? _ended;

  Iterable<Line> _message(ChatMessage m) sync* {
    if (m.tool case final tool?) {
      yield [
        Span(
          oneRow('${_tool[tool.status]} ${tool.title}', screen.size.columns),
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
    yield [Span(tr('permission'), Style.bold), Span(' · ${q.title}')];
    if (q.detail case final detail?) yield [Span(detail)];
    if (q.reason case final reason?) yield [Span(reason)];
    String label(int i) {
      final option = q.options[i];
      final name = switch (option.kind) {
        'allow_once' ||
        'allow_always' ||
        'reject_once' ||
        'reject_always' => tr(option.kind),
        _ => option.name,
      };
      return '${i + 1}  $name';
    }

    for (var i = 0; i < q.options.length; i++) {
      yield [
        Span(label(i), _choice.selected == i ? Style.cursor : Style.normal),
      ];
    }
    if (_choice.selected case final selected?) {
      yield [Span(oneRow(label(selected), screen.size.columns), Style.bold)];
    }
    yield [Span(tr(_choice.selected == null ? 'choose' : 'confirm'))];
  }

  void draw() {
    final messages = session.messages;
    final active = session.currentTurn;
    final fixed = <Line>[], live = <Line>[];
    final start = _last == null ? 0 : messages.lastIndexOf(_last!) + 1;
    for (final m in messages.skip(start)) {
      if (active != null && m.turn == active.id) {
        live.addAll(_message(m));
      } else {
        fixed.addAll(_message(m));
        _last = m;
      }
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
    final pending = session.pendingPermissions.firstOrNull;
    if (_question != pending) {
      _choice = Choice();
      _question = pending;
    }
    if (pending != null) {
      live.addAll(_prompt(pending));
    } else if (session.pendingQuestions.isNotEmpty) {
      live.add([Span(tr('question'))]);
    } else {
      live.add([Span(tr(active == null ? 'ready' : 'working'))]);
      final tail = composer.after.characters;
      live.add([
        Span('› ${composer.before}'),
        Span(
          tail.firstOrNull == '\n' ? ' ' : tail.firstOrNull ?? ' ',
          Style.cursor,
        ),
        Span(
          tail.firstOrNull == '\n' ? composer.after : tail.skip(1).toString(),
        ),
      ]);
    }
    screen.draw(fixed, live);
  }

  Future<void> press(Stroke stroke) async {
    if (stroke.key == Key.escape || stroke.key == Key.interrupt) {
      if (session.currentTurn != null) await session.cancel();
      return;
    }
    if (_question case final q?) {
      final answer = _choice.press(stroke, q.options.length);
      if (answer != null &&
          identical(q, session.pendingPermissions.firstOrNull)) {
        session.choosePermission(q.options[answer]);
      }
    } else if (session.pendingQuestions.isEmpty) {
      final prompt = composer.press(stroke);
      if (prompt != null) await session.send(prompt);
    }
  }
}
