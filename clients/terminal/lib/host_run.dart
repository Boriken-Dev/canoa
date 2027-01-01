/// The terminal against the host: which agent, which earlier session, then the conversation.
library;

import 'dart:async';
import 'dart:io';

import 'package:canoa_client/acp/hub_wire.dart';
import 'package:canoa_client/control/control_client.dart';
import 'package:canoa_client/control/program_link.dart';
import 'package:caney_tui/caney_tui.dart';
import 'package:coqui_acp_chat/coqui_acp_chat.dart' hide Choice;

import 'args.dart';
import 'chat.dart';
import 'files.dart';
import 'host_session.dart';

/// A numbered list. Plain mode prints it once. Null means the person left.
Future<int?> pickLines({
  required bool plain,
  required String title,
  required List<String> labels,
  TerminalDrive? drive,
}) async {
  final linesOnce = plain || drive?.term == 'dumb' || (drive == null && (!stdout.hasTerminal || Platform.environment['TERM'] == 'dumb'));
  if (labels.isEmpty) return null;
  final choice = Choice(labels);
  int? picked;
  var quit = false;
  var printed = false;
  late final TerminalProgram program;
  void draw(ProgramScreen screen) {
    final rows = <Line>[
      [Span(disclose(title), Style.bold)],
      ...choice.lines().map((line) => [for (final span in line) Span(disclose(span.text), span.style)]),
      [Span(tr(choice.selected == null ? 'choose' : 'confirm'))],
    ];
    if (linesOnce) {
      if (printed) return;
      printed = true;
      screen.draw(rows, const []);
      return;
    }
    screen.draw(const [], rows);
  }

  void press(Stroke stroke) {
    final id = keyTable.idOf(stroke);
    if (id == 'exit' || id == 'interrupt' || id == 'stop_turn_esc') {
      quit = true;
      program.leave(0);
      return;
    }
    final answer = choice.press(stroke);
    if (answer != null) {
      picked = answer;
      program.leave(0);
    }
  }

  program = drive == null
      ? TerminalProgram(plain: plain, draw: draw, press: press)
      : TerminalProgram.drive(drive, plain: plain, draw: draw, press: press);
  await program.run(start: () => program.redraw());
  return quit ? null : picked;
}

/// Opens the host in the current folder and runs one of its sessions.
Future<int> runHost(TuiArgs args) async {
  final cwd = Directory.current.absolute.path;
  final program = hostProgram(named: args.host);
  final opened = await _control(program);
  if (opened == null) return 1;
  final link = opened.link;
  try {
    final agents = await readAgents(opened.control);
    if (agents.isEmpty) {
      stderr.writeln(tr('no_agent'));
      return 1;
    }
    if (args.agent != null && !agents.any((agent) => agent.name == args.agent)) {
      stderr.writeln(tr('unknown_agent', {'name': args.agent}));
      return 1;
    }
    bool offered(ListedSession session) => agents.any((agent) => agent.name == session.entry);
    ListedSession? earlier;
    final String entry;
    if (args.resume) {
      final id = args.resumeId;
      final sessions = await readSessions(opened.control, cwd, enough: id == null ? null : (session) => session.named(id));
      final chosen = await _resume(args, sessions, args.plain);
      if (chosen.quit) return 0;
      final resumed = chosen.session;
      if (resumed == null) return 1;
      if (!offered(resumed)) {
        stderr.writeln(tr('unknown_agent', {'name': resumed.entry}));
        return 1;
      }
      earlier = resumed;
      entry = resumed.entry;
    } else {
      var agent = agentToOpen(agents, named: args.agent);
      agent ??= rememberedAgent(agents, await readSessions(opened.control, cwd, enough: offered));
      if (agent == null) {
        final index = await pickLines(
          plain: args.plain,
          title: tr('agents'),
          labels: [for (final one in agents) one.title],
        );
        if (index == null) return 0;
        agent = agents[index];
      }
      entry = agent.name;
    }
    return await _conversation(
      plain: args.plain,
      open: () => openEntry(
        link: link,
        control: opened.control,
        entry: entry,
        cwd: cwd,
        resumeId: earlier?.sessionId,
        title: earlier?.title ?? '',
      ),
    );
  } on ProgramEnded catch (error) {
    stderr.writeln(error.message);
    return 1;
  } finally {
    await link.close();
  }
}

Future<({ProgramLink link, ControlClient control})?> _control(String program) async {
  try {
    return await openControl(program, language: terminalLanguage());
  } on ProgramEnded catch (error) {
    stderr.writeln(error.message);
    return null;
  }
}

/// The session `--resume` names, or the one the person picks.
Future<({ListedSession? session, bool quit})> _resume(TuiArgs args, List<ListedSession> sessions, bool plain) async {
  final id = args.resumeId;
  if (id != null) {
    final found = sessions.where((session) => session.named(id)).firstOrNull;
    if (found == null) stderr.writeln(tr('resume_empty'));
    return (session: found, quit: false);
  }
  if (sessions.isEmpty) {
    stderr.writeln(tr('resume_empty'));
    return (session: null, quit: false);
  }
  final index = await pickLines(
    plain: plain,
    title: tr('sessions'),
    labels: [for (final session in sessions) sessionLabel(session)],
  );
  if (index == null) return (session: null, quit: true);
  return (session: sessions[index], quit: false);
}

/// The conversation [open] starts, drawn until the person leaves. The link stays the caller's.
Future<int> _conversation({required bool plain, required Future<LinkedChat> Function() open}) async {
  LinkedChat? chat;
  Conversation? conversation;
  StreamSubscription<HubEvent>? answers;
  Object? failure;
  var left = false;
  var ending = 0;
  late final TerminalProgram program;

  void quit(int code) {
    if (left) return;
    left = true;
    ending = code;
    program.leave(code);
  }

  Future<void> fail(Object? cause) {
    if (left) return Future<void>.value();
    left = true;
    ending = 1;
    failure ??= cause;
    program.leave(1);
    return Future<void>.value();
  }

  program = TerminalProgram(
    plain: plain,
    draw: (screen) {
      final current = conversation;
      if (current == null) {
        screen.draw(const [], [
          [Span(tr('connecting'))],
        ]);
        return;
      }
      current.size = screen.size;
      current.render(screen.draw);
      if (current.session.status == ChatStatus.disconnected) unawaited(fail(null));
    },
    press: (stroke) async {
      final id = keyTable.idOf(stroke);
      final current = conversation;
      if ((current == null || current.exits(stroke)) && (id == 'exit' || id == 'interrupt')) {
        quit(0);
        return;
      }
      if (current == null || left) return;
      if (current.exits(stroke)) {
        quit(0);
        return;
      }
      try {
        await current.press(stroke);
      } on StateError catch (error) {
        if (error.message != 'No active connected ACP session') rethrow;
      }
    },
    farewell: (error) {
      if (ending == 0 && error == null && failure == null) return const [];
      final cause = failure ?? error;
      final why = cause is ProgramEnded
          ? cause.message
          : cause?.toString().split('\n').first ?? tr('closed');
      return [
        [Span('${tr(conversation == null ? 'error' : 'closed')} · ${oneRow(why, 320)}')],
      ];
    },
  );

  final code = await program.run(
    start: () async {
      program.redraw();
      try {
        final opened = await open();
        if (left) {
          await opened.close();
          return;
        }
        chat = opened;
        final shown = Conversation(opened.session)..plain = plain;
        final folder = opened.session.cwd ?? '';
        Future<List<String>>? mentions;
        shown.completeFiles = (prefix) async {
          if (folder.isEmpty) return const [];
          mentions ??= mentionPaths(opened.control, folder);
          return matchingPaths(await mentions!, prefix);
        };
        conversation = shown;
        answers = watchAnswers(opened, shown.note);
        opened.session.addListener(program.redraw);
        program.redraw();
      } catch (error) {
        await fail(error);
      }
    },
  );
  await answers?.cancel();
  final opened = chat;
  if (opened != null) {
    try {
      await opened.close().timeout(const Duration(milliseconds: 500));
    } on TimeoutException {
      // The terminal is already as it was. Closing the link ends the rest.
    }
  }
  return code;
}
