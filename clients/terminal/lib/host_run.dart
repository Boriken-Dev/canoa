/// The terminal against the host: which agent, which earlier session, then the conversation.
library;

import 'dart:async';
import 'dart:io';

import 'package:canoa_client/acp/hub_wire.dart';
import 'package:canoa_client/asks/asks_host.dart';
import 'package:canoa_client/asks/asks_model.dart';
import 'package:canoa_client/control/control_client.dart';
import 'package:canoa_client/control/program_link.dart';
import 'package:caney_tui/caney_tui.dart';
import 'package:coqui_acp_chat/coqui_acp_chat.dart' hide Choice;

import 'args.dart';
import 'chat.dart';
import 'files.dart';
import 'for_you.dart';
import 'host_session.dart';
import 'keys.dart';
import 'piped_input.dart';

/// A numbered list. Plain mode prints it once. Null means the person left.
Future<int?> pickLines({
  required bool plain,
  required String title,
  required List<String> labels,
  TerminalDrive? drive,
  TerminalKeys? keys,
}) async {
  final bindings = keys ?? defaultKeys;
  final linesOnce = terminalIsPlain(plain, drive);
  if (labels.isEmpty) return null;
  final choice = Choice(labels.map(disclose).toList());
  final numbered = NumberedList([
    for (final (index, label) in labels.indexed)
      PickItem(index, label: disclose(label)),
  ], again: tr('pick_again'));
  int? picked;
  var quit = false;
  final heading = [Span(disclose(title), Style.bold)];
  final intro = <Line>[heading];
  late final TerminalProgram program;
  void draw(ProgramScreen screen) {
    if (linesOnce) {
      screen.draw([...intro, ...numbered.unwritten()], const []);
      intro.clear();
      return;
    }
    final rows = <Line>[
      heading,
      ...choice.lines().map(
        (line) => [
          for (final span in line) Span(disclose(span.text), span.style),
        ],
      ),
      [
        Span(
          tr(
            choice.selected == null ? 'choose' : 'confirm',
            const {},
            bindings,
          ),
        ),
      ],
    ];

    screen.draw(const [], rows);
  }

  void press(Stroke stroke) {
    final id = bindings.idOf(stroke, plain: linesOnce);
    if (id == 'exit' || id == 'interrupt' || id == 'stop_turn_esc') {
      quit = true;
      program.leave(0);
      return;
    }
    final pieceStroke = bindings.forPiece(stroke, id);
    if (pieceStroke == null) return;
    final answer = linesOnce
        ? numbered.press(pieceStroke)?.value
        : choice.press(pieceStroke);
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
///
/// [drive] stands in for the console. [environment] and [arguments] are how a test starts the host
/// away from the person's own folders.
Future<int> runHost(
  TuiArgs args, {
  TerminalDrive? drive,
  String? workingDirectory,
  Map<String, String>? environment,
  bool includeParentEnvironment = true,
  List<String> arguments = const ['link'],
}) async {
  final cwd = workingDirectory ?? Directory.current.absolute.path;
  final program = hostProgram(named: args.host);
  final opened = await _control(
    program,
    workingDirectory: cwd,
    environment: environment,
    includeParentEnvironment: includeParentEnvironment,
    arguments: arguments,
  );
  if (opened == null) return 1;
  final link = opened.link;
  try {
    final agents = await readAgents(opened.control);
    if (agents.isEmpty) {
      stderr.writeln(tr('no_agent'));
      return 1;
    }
    if (args.agent != null &&
        !agents.any((agent) => agent.name == args.agent)) {
      stderr.writeln(tr('unknown_agent', {'name': args.agent}));
      return 1;
    }
    final config = await opened.control.call('config/get', {
      'sections': ['shortcuts', 'terminal_shortcuts'],
    });
    final keys = TerminalKeys.fromSections(
      config is Map ? config['sections'] : null,
    );
    bool offered(ListedSession session) =>
        agents.any((agent) => agent.name == session.entry);
    ListedSession? earlier;
    final String entry;
    if (args.resume) {
      final id = args.resumeId;
      final sessions = await readSessions(
        opened.control,
        cwd,
        enough: id == null ? null : (session) => session.named(id),
      );
      final chosen = await _resume(args, sessions, args.plain, keys);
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
      agent ??= rememberedAgent(
        agents,
        await readSessions(opened.control, cwd, enough: offered),
      );
      if (agent == null) {
        final index = await pickLines(
          plain: args.plain,
          title: tr('agents'),
          labels: [for (final one in agents) one.title],
          keys: keys,
        );
        if (index == null) return 0;
        agent = agents[index];
      }
      entry = agent.name;
    }
    return await _conversation(
      plain: args.plain,
      quiet: args.quiet,
      drive: drive,
      cwd: cwd,
      control: opened.control,
      keys: keys,
      entry: entry,
      resumeId: earlier?.sessionId,
      title: earlier?.title ?? '',
      open: ({String? resumeId, required String entry, String title = ''}) =>
          openEntry(
            link: link,
            control: opened.control,
            entry: entry,
            cwd: cwd,
            resumeId: resumeId,
            title: title,
          ),
    );
  } on ProgramEnded catch (error) {
    stderr.writeln(error.message);
    return 1;
  } on LinkEnded catch (error) {
    // The program's own line says why: a mistake in its configuration, or another host on the home.
    stderr.writeln(
      await link.ended.timeout(
        const Duration(seconds: 2),
        onTimeout: () => error.message,
      ),
    );
    return 1;
  } on ControlFailed catch (error) {
    stderr.writeln(error.message);
    return 1;
  } finally {
    await link.close();
  }
}

Future<({ProgramLink link, ControlClient control})?> _control(
  String program, {
  String? workingDirectory,
  Map<String, String>? environment,
  bool includeParentEnvironment = true,
  List<String> arguments = const ['link'],
}) async {
  try {
    return await openControl(
      program,
      workingDirectory: workingDirectory,
      environment: environment,
      includeParentEnvironment: includeParentEnvironment,
      arguments: arguments,
      language: terminalLanguage(),
    );
  } on ProgramEnded catch (error) {
    stderr.writeln(error.message);
    return null;
  }
}

/// The session `--resume` names, or the one the person picks.
Future<({ListedSession? session, bool quit})> _resume(
  TuiArgs args,
  List<ListedSession> sessions,
  bool plain,
  TerminalKeys keys,
) async {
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
    keys: keys,
  );
  if (index == null) return (session: null, quit: true);
  return (session: sessions[index], quit: false);
}

/// The conversation [open] starts, drawn until the person leaves. `/new` and `/resume` open another
/// on the same link. The link stays the caller's.
Future<int> _conversation({
  required bool plain,
  required bool quiet,
  required String cwd,
  required ControlClient control,
  required TerminalKeys keys,
  required String entry,
  required Future<LinkedChat> Function({
    String? resumeId,
    required String entry,
    String title,
  })
  open,
  String? resumeId,
  String title = '',
  TerminalDrive? drive,
}) async {
  LinkedChat? chat;
  Conversation? conversation;
  StreamSubscription<HubEvent>? answers;
  Object? failure;
  var left = false;
  var ending = 0;
  final early = <Stroke>[];
  var ready = false;
  final linesOnce = terminalIsPlain(plain, drive);
  final asks = AsksModel(ControlAsksHost.connected(control));
  late final TerminalProgram program;

  void quit(int code) {
    if (left) return;
    left = true;
    ending = code;
    program.leave(code);
  }

  final piped = PipedInput(quit);

  Future<void> fail(Object? cause) {
    if (left) return Future<void>.value();
    left = true;
    ending = 1;
    failure ??= cause;
    program.leave(1);
    return Future<void>.value();
  }

  void draw(ProgramScreen screen) {
    final current = conversation;
    if (current == null) {
      screen.draw(const [], [
        [Span(tr('connecting'))],
      ]);
      return;
    }
    current.size = screen.size;
    current.render(screen.draw);
    if (current.session.status == ChatStatus.disconnected)
      unawaited(fail(null));
  }

  Future<void> press(Stroke stroke) async {
    final id = keys.idOf(stroke, plain: linesOnce);
    final current = conversation;
    if ((current == null || current.exits(stroke)) &&
        (id == 'exit' || id == 'interrupt')) {
      quit(0);
      return;
    }
    if (left) return;
    if (current == null || !ready) {
      early.add(stroke);
      return;
    }
    if (current.exits(stroke)) {
      quit(0);
      return;
    }
    try {
      await piped.press(() => current.press(stroke));
    } on StateError catch (error) {
      if (error.message != 'No active connected ACP session') rethrow;
    }
  }

  void changed() {
    if (!left) piped.look();
    program.redraw();
  }

  /// Gives the conversation what was typed while it opened, in its order, once its first frame is drawn.
  Future<void> catchUp() async {
    await Future<void>.delayed(const Duration(milliseconds: 30));
    ready = true;
    final typed = early.toList();
    early.clear();
    await Future.wait([for (final stroke in typed) press(stroke)]);
  }

  List<Line> farewell(Object? error) {
    if (ending != 1 && error == null && failure == null) return const [];
    final cause = failure ?? error;
    final why = cause is ProgramEnded
        ? cause.message
        : cause?.toString().split('\n').first ?? tr('closed');
    return [
      [
        Span(
          '${tr(conversation == null ? 'error' : 'closed')} · ${oneRow(why, 320)}',
        ),
      ],
    ];
  }

  program = drive == null
      ? TerminalProgram(
          plain: plain,
          draw: draw,
          press: press,
          inputEnded: piped.ended,
          farewell: farewell,
        )
      : TerminalProgram.drive(
          drive,
          plain: plain,
          draw: draw,
          press: press,
          inputEnded: piped.ended,
          farewell: farewell,
        );

  late Future<void> Function({
    String? resumeId,
    required String entry,
    String title,
  })
  swap;

  Future<void> show(LinkedChat opened, String banner) async {
    chat = opened;
    final shown = Conversation(opened.session, keys: keys)
      ..plain = linesOnce
      ..handTerminal = program.suspend
      ..takesImages = opened.connection.client.takesImages
      ..quiet = quiet
      ..inFront = conversation?.inFront
      ..osc = program.osc;
    shown.note(banner);
    if (conversation == null && keys.rejected.isNotEmpty) {
      shown.note(tr('keys_rejected', {'ids': keys.rejected.join(', ')}));
    }
    final folder = opened.session.cwd ?? cwd;
    shown.forYou = ForYou(asks, folder, plain: linesOnce);
    Future<List<String>>? mentions;
    shown.completeFiles = (prefix) async {
      if (folder.isEmpty) return const [];
      mentions ??= mentionPaths(opened.control, folder);
      return matchingPaths(await mentions!, prefix);
    };
    shown.onNew = () => swap(entry: opened.session.agent);
    shown.onResume = (id) async {
      final sessions = await readSessions(control, cwd);
      final found = sessions.where((session) => session.named(id)).firstOrNull;
      if (found == null) {
        shown.note(tr('resume_empty'));
        return;
      }
      await swap(
        resumeId: found.sessionId,
        entry: found.entry,
        title: found.title,
      );
    };
    shown.listSessions = () async {
      final sessions = await readSessions(control, cwd);
      return [
        for (final session in sessions)
          (id: session.sessionId, label: sessionLabel(session)),
      ];
    };
    conversation = shown;
    answers = watchAnswers(opened, shown.note);
    opened.session.addListener(changed);
    piped.show(shown);
    changed();
  }

  swap = ({String? resumeId, required String entry, String title = ''}) async {
    // The host opens one stream for an entry. The one in use is closed before the next.
    final previous = chat;
    final previousAnswers = answers;
    if (previous != null) {
      previous.session.removeListener(changed);
      await previousAnswers?.cancel();
      answers = null;
      chat = null;
      conversation = null;
      ready = false;
      program.redraw();
      await previous.releaseSession();
    }
    final LinkedChat opened;
    try {
      opened = await open(resumeId: resumeId, entry: entry, title: title);
    } catch (error) {
      if (left) return;
      final before = previous?.session;
      if (before == null) return fail(error);
      // A conversation with nothing said may not be kept, so it starts again instead.
      final earlier = before.messages.isEmpty ? null : before.sessionId;
      try {
        final back = await open(
          resumeId: earlier,
          entry: before.agent,
          title: before.title,
        );
        if (left) return await back.releaseSession();
        await show(back, tr(earlier == null ? 'opened' : 'resumed'));
        final why = error.toString().split('\n').first;
        conversation?.note('${tr('error')} · ${oneRow(disclose(why), 320)}');
        await catchUp();
      } catch (_) {
        await fail(error);
      }
      return;
    }
    if (left) {
      await opened.releaseSession();
      return;
    }
    final banner = resumeId == null
        ? tr('opened')
        : title.trim().isEmpty
        ? tr('resumed')
        : '${tr('resumed')}  ${oneRow(disclose(title), 200)}';
    await show(opened, banner);
    await catchUp();
  };

  final code = await program.run(
    start: () async {
      asks.addListener(changed);
      unawaited(asks.start());
      program.redraw();
      try {
        final opened = await open(
          resumeId: resumeId,
          entry: entry,
          title: title,
        );
        if (left) {
          await opened.releaseSession();
          return;
        }
        await show(opened, resumeId == null ? tr('opened') : tr('resumed'));
        await catchUp();
      } catch (error) {
        await fail(error);
      }
    },
  );
  asks.dispose();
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
