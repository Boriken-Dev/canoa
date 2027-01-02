/// The terminal against the host: which agent, which earlier session, then the conversation.
library;

import 'dart:async';
import 'dart:io';

import 'package:canoa_client/acp/hub_wire.dart';
import 'package:canoa_client/asks/asks_host.dart';
import 'package:canoa_client/asks/asks_model.dart';
import 'package:canoa_client/control/control_client.dart';
import 'package:canoa_client/control/program_link.dart';
import 'package:canoa_client/ledger/host_conversation.dart';
import 'package:caney_tui/caney_tui.dart';
import 'package:coqui_acp_chat/coqui_acp_chat.dart' hide Choice;

import 'args.dart';
import 'chat.dart';
import 'conversation_handoff.dart';
import 'conversation_picker.dart';
import 'files.dart';
import 'for_you.dart';
import 'host_session.dart';
import 'keys.dart';
import 'open_conversations.dart';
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
  Future<ProcessResult> Function(String, List<String>)? runProgram,
  Future<void> Function(Uri)? openBrowser,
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
  final run =
      runProgram ??
      (String path, List<String> args) => Process.run(
        path,
        args,
        workingDirectory: cwd,
        environment: environment,
        includeParentEnvironment: includeParentEnvironment,
      );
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
      agentTitles: {for (final agent in agents) agent.name: agent.title},
      entry: entry,
      resumeId: earlier?.sessionId,
      title: earlier?.title ?? '',
      handoff: (chat) => ConversationHandoff.load(
        HostConversation(chat.session.agent, chat.session.sessionId!),
        link: link,
        control: opened.control,
        shared: chat.hub.shared,
        locate: () async {
          final result = await run(program, ['ui', '--locate']);
          if (result.exitCode == 0) return null;
          return tr(
            Platform.isLinux &&
                    (environment?['DISPLAY'] ??
                            Platform.environment['DISPLAY'] ??
                            '')
                        .isEmpty &&
                    (environment?['WAYLAND_DISPLAY'] ??
                            Platform.environment['WAYLAND_DISPLAY'] ??
                            '')
                        .isEmpty
                ? 'open_no_display'
                : 'open_no_desktop',
          );
        },
        desktop: (key) async {
          final result = await run(program, ['ui', HostConversation.flag, key]);
          if (result.exitCode != 0) {
            throw StateError(result.stderr.toString().trim());
          }
        },
        browser: openBrowser ?? openHandoffBrowser,
      ),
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
  required Map<String, String> agentTitles,
  required String entry,
  required Future<ConversationHandoff> Function(LinkedChat) handoff,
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
  final openChats = OpenConversations();
  final chats =
      <
        ChatSession,
        ({
          LinkedChat linked,
          Conversation view,
          StreamSubscription<HubEvent> answers,
          void Function() changed,
        })
      >{};
  Conversation? currentView() => chats[openChats.shown]?.view;
  String titleOf(ChatSession session) =>
      session.title.trim().isEmpty ? tr('untitled') : session.title;
  ConversationPicker? picker;
  bool? focused;
  final closing = <ChatSession>{};
  final notices = <Line>[];
  var plainCommand = false;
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
    final current = currentView();
    if (current == null) {
      screen.draw(const [], [
        [Span(tr('connecting'))],
      ]);
      return;
    }
    current.size = screen.size;
    void frame(Iterable<Line> fixed, Iterable<Line> live) {
      final count = openChats.needingYou;
      screen.draw(
        [...notices, ...fixed],
        [
          ...live,
          if (count > 0)
            ...statusLine([
              StatusPart(
                tr(count == 1 ? 'session_needs_you' : 'sessions_need_you', {
                  'n': count,
                }),
              ),
            ], columns: screen.size.columns),
        ],
      );
      notices.clear();
    }

    if (picker case final list?) {
      final fixed = <Line>[], live = <Line>[];
      list.draw(fixed, live, screen.size);
      frame(fixed, live);
    } else {
      current.render(frame);
    }
    if (current.session.status == ChatStatus.disconnected &&
        chats.length == 1 &&
        !closing.contains(current.session) &&
        ready) {
      unawaited(fail(null));
    }
  }

  void listOpen() {
    final sessions = openChats.ordered();
    currentView()?.hide();
    picker = ConversationPicker(sessions, [
      for (final session in sessions)
        [
          disclose(titleOf(session)),
          disclose(agentTitles[session.agent] ?? session.agent),
          if (session.cwd case final folder? when !sameFolder(folder, cwd))
            disclose(folder),
          tr('session.state.${openChats.state(session).name}'),
        ].join(' · '),
    ], plain: linesOnce);
    program.redraw();
  }

  void showSession(ChatSession session) {
    final previous = currentView();
    previous?.hide();
    openChats.show(session);
    final view = currentView()!;
    if (previous != view) {
      view.inFront = focused;
      view.showAgain();
      notices.add([
        Span(disclose(tr('viewing', {'title': titleOf(session)}))),
      ]);
    }
    piped.show(view);
    program.redraw();
  }

  Future<void> release(ChatSession session) async {
    final chat = chats.remove(session)!;
    chat.view.hide();
    session.removeListener(chat.changed);
    piped.forget(chat.view);
    openChats.remove(session);
    await chat.answers.cancel();
    await chat.linked.releaseSession();
  }

  Future<void> closeSession(ChatSession session) async {
    final chat = chats[session];
    if (chat == null || !closing.add(session)) return;
    try {
      await chat.linked.endSession();
      if (left) return;
      final shown = openChats.shown == session;
      final released = release(session);
      if (shown) {
        final next = openChats.ordered().firstOrNull;
        if (next != null) showSession(next);
      }
      await released;
      if (chats.isEmpty) quit(0);
    } on Object catch (error) {
      if (left) return;
      final view = currentView();
      if (view == null) {
        await fail(error);
      } else {
        view.note(tr('close_failed', {'why': oneRow(error.toString(), 240)}));
      }
    } finally {
      closing.remove(session);
      program.redraw();
    }
  }

  Future<void> press(Stroke stroke) async {
    final id = keys.idOf(stroke, plain: linesOnce);
    final current = currentView();
    if (current == null && (id == 'exit' || id == 'interrupt')) {
      quit(0);
      return;
    }
    if (left) return;
    if (current == null || !ready) {
      early.add(stroke);
      return;
    }
    if (stroke.focus case final focus?) {
      current.inFront = focused = focus;
      program.redraw();
      return;
    }
    if (plainCommand && id == 'enter') {
      plainCommand = false;
      return;
    }
    if (picker case final list?) {
      if (id == 'interrupt' ||
          id == 'stop_turn_esc' ||
          stroke.chord?.key == 'Esc' ||
          id == 'open_sessions') {
        picker = null;
      } else if (keys.forPiece(stroke, id) case final piece?) {
        final picked = list.press(piece);
        if (picked != null) {
          picker = null;
          if (picked.session case final session?) {
            if (picked.close) {
              await closeSession(session);
            } else {
              showSession(session);
            }
          }
        }
      }
      program.redraw();
      return;
    }
    if (id == 'open_sessions' ||
        linesOnce &&
            stroke.chord == null &&
            stroke.text.trim() == '/sessions') {
      plainCommand = linesOnce;
      listOpen();
      return;
    }
    if (linesOnce && stroke.chord == null && stroke.text.trim() == '/close') {
      plainCommand = true;
      await closeSession(current.session);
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
    final lines = <Line>[];
    if (ending == 1 || error != null || failure != null) {
      final cause = failure ?? error;
      final why = cause is ProgramEnded
          ? cause.message
          : cause?.toString().split('\n').first ?? tr('closed');
      lines.add([
        Span(
          '${tr(currentView() == null ? 'error' : 'closed')} · ${oneRow(why, 320)}',
        ),
      ]);
    }
    final others = chats.entries.where((chat) => chat.key != openChats.shown);
    if (others.isNotEmpty) {
      final kept = others
          .where(
            (chat) =>
                chat.value.linked.hub.shared &&
                chat.key.status != ChatStatus.disconnected,
          )
          .length;
      lines.add([
        Span(
          tr('sessions_leaving', {'kept': kept, 'ended': others.length - kept}),
        ),
      ]);
    }
    return lines;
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

  void show(LinkedChat opened, String banner) {
    final previous = currentView();
    previous?.hide();
    final shown =
        Conversation(opened.session, keys: keys, subagents: opened.subagents)
          ..plain = linesOnce
          ..handTerminal = program.suspend
          ..takesImages = opened.connection.client.takesImages
          ..quiet = quiet
          ..inFront = focused
          ..osc = program.osc;
    shown.note(banner);
    if (previous == null && keys.rejected.isNotEmpty) {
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
    shown.onSessions = listOpen;
    shown.onClose = () => closeSession(opened.session);
    shown.handoff = () => handoff(opened);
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
    void updated() {
      if (left) return;
      if (openChats.changed(opened.session) && !quiet) {
        final notice = tr('notice_other_question', {
          'title': titleOf(opened.session),
        });
        notices.add([Span(oneRow(disclose(notice), 240))]);
        program.bell();
      }
      changed();
    }

    openChats.add(
      opened.session,
      childNeedsYou: () => opened.subagents.needsYou,
    );
    chats[opened.session] = (
      linked: opened,
      view: shown,
      answers: watchAnswers(opened, shown.note),
      changed: updated,
    );
    opened.session.addListener(updated);
    piped.show(shown);
    changed();
  }

  swap = ({String? resumeId, required String entry, String title = ''}) async {
    if (left || !ready) return;
    final existing = resumeId == null
        ? null
        : openChats.sessions
              .where(
                (session) =>
                    session.agent == entry && session.sessionId == resumeId,
              )
              .firstOrNull;
    if (existing != null) {
      showSession(existing);
      return;
    }
    ready = false;
    final LinkedChat opened;
    try {
      opened = await open(resumeId: resumeId, entry: entry, title: title);
    } catch (error) {
      if (left) return;
      final why = error.toString().split('\n').first;
      currentView()?.note('${tr('error')} · ${oneRow(disclose(why), 320)}');
      await catchUp();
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
    show(opened, banner);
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
        show(opened, resumeId == null ? tr('opened') : tr('resumed'));
        await catchUp();
      } catch (error) {
        await fail(error);
      }
    },
  );
  left = true;
  asks.dispose();
  try {
    await Future.wait([
      for (final session in chats.keys.toList()) release(session),
      control.close(),
    ]).timeout(const Duration(milliseconds: 500));
  } on TimeoutException {
    // The terminal is already as it was. Closing the link ends the rest.
  }
  return code;
}
