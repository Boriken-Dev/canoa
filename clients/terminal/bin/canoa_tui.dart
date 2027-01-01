import 'dart:async';
import 'dart:convert';
import 'dart:io';

import 'package:canoa_terminal/args.dart';
import 'package:canoa_terminal/chat.dart';
import 'package:canoa_terminal/files.dart';
import 'package:canoa_terminal/host_run.dart';
import 'package:canoa_terminal/keys.dart';
import 'package:canoa_terminal/piped_input.dart';
import 'package:caney_tui/caney_tui.dart';
import 'package:coqui_acp/coqui_acp.dart';
import 'package:coqui_acp_chat/coqui_acp_chat.dart';

Future<void> main(List<String> args) async {
  if (args.length == 1 && args.single == '--help') {
    stdout.writeln(tr('usage'));
    return;
  }
  final TuiArgs parsed;
  try {
    parsed = TuiArgs.parse(args);
  } on FormatException catch (error) {
    stderr.writeln(error.message);
    stderr.writeln(tr('usage'));
    exit(64);
  }
  if (parsed.opensHost) {
    exit(await runHost(parsed));
  }
  exit(await run(parsed.program, plain: parsed.plain, quiet: parsed.quiet));
}

Future<int> run(
  List<String> args, {
  required bool plain,
  bool quiet = false,
}) async {
  final store = ChatStore();
  final ready = Completer<void>();
  Process? child;
  AcpChatConnection? link;
  Conversation? conversation;
  Object? failure;
  Future<void>? errors;
  var tail = '';
  int? status;
  var left = false;
  var ending = 0;
  late final TerminalProgram program;

  Future<void> noted() async {
    final agent = child;
    final reading = errors;
    try {
      await Future.wait<void>([
        if (agent != null)
          agent.exitCode.then<void>((code) {
            status = code;
          }),
        if (reading != null) reading,
      ]).timeout(const Duration(milliseconds: 200));
    } on TimeoutException {
      // Whatever has arrived is the reason we can give.
    }
  }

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
    return () async {
      await noted();
      program.leave(1);
    }();
  }

  List<Line> farewell(Object? error) {
    if (ending != 1 && error == null) return const [];
    final cause = failure ?? error;
    final reason = clean(tail).trim().split(RegExp(r'\s+')).join(' ');
    final why = reason.isNotEmpty
        ? reason
        : switch (cause) {
            ProcessException e => '${e.executable} · ${e.message}',
            _ when status != null && (cause == null || status != 0) => tr(
              'exit_status',
              {'code': status},
            ),
            _ => cause?.toString().split('\n').first ?? tr('closed'),
          };
    return [
      [
        Span(
          '${tr(conversation == null ? 'error' : 'closed')} · ${oneRow(why, 320)}',
        ),
      ],
    ];
  }

  program = TerminalProgram(
    plain: plain,
    draw: (screen) {
      final chat = conversation;
      if (chat == null) {
        screen.draw(const [], [
          [Span(tr('connecting'))],
        ]);
        return;
      }
      chat.size = screen.size;
      chat.render(screen.draw);
      if (chat.session.status == ChatStatus.disconnected) unawaited(fail(null));
    },
    press: (stroke) async {
      final id = defaultKeys.idOf(stroke, plain: terminalIsPlain(plain));
      final chat = conversation;
      if ((chat == null || chat.exits(stroke)) &&
          (id == 'exit' || id == 'interrupt')) {
        quit(0);
        return;
      }
      if (chat == null) {
        await ready.future;
        if (left) return;
      }
      final readyChat = conversation;
      if (readyChat == null || left) return;
      if (readyChat.exits(stroke)) {
        quit(0);
        return;
      }
      try {
        await piped.press(() => readyChat.press(stroke));
      } on StateError catch (error) {
        // The stop is already on the screen. Nothing is attached to hear it, and the next Ctrl+C leaves.
        if (error.message != 'No active connected ACP session') rethrow;
      }
    },
    inputEnded: piped.ended,
    farewell: farewell,
  );

  final code = await program.run(
    start: () async {
      program.redraw();
      try {
        final agent = await Process.start(args.first, args.skip(1).toList());
        child = agent;
        final errDone = Completer<void>();
        errors = errDone.future;
        agent.stderr
            .transform(const Utf8Decoder(allowMalformed: true))
            .listen(
              (part) {
                tail += part;
                if (tail.length > 4096) {
                  tail = tail.substring(tail.length - 4096);
                }
              },
              onError: (Object _) {
                if (!errDone.isCompleted) errDone.complete();
              },
              onDone: () {
                if (!errDone.isCompleted) errDone.complete();
              },
              cancelOnError: true,
            );
        unawaited(() async {
          try {
            await agent.stdin.done;
          } catch (error) {
            await fail(error);
          }
        }());
        unawaited(
          agent.exitCode.then((code) {
            status = code;
            unawaited(fail(null));
          }),
        );
        final connection = AcpChatConnection.routed(
          store,
          (decide, ask) => AcpClient(
            incoming: agent.stdout
                .transform(utf8.decoder)
                .transform(const LineSplitter()),
            send: (line) async {
              agent.stdin.writeln(line);
              await agent.stdin.flush();
            },
            decider: (request) => decide(visibleRequest(request)),
            textFlush: 1,
          ),
        );
        link = connection;
        await connection.client.initialize();
        final cwd = Directory.current.absolute.path;
        final opened = await connection.client.openSession(cwd: cwd);
        if (left) return;
        final session =
            store.add(
                title: '',
                agent: args.first,
                sessionId: opened.id,
                cwd: cwd,
              )
              ..applyOpened(opened)
              ..attach(connection);
        final shown = conversation = Conversation(session)
          ..plain = terminalIsPlain(plain)
          ..handTerminal = program.suspend
          ..takesImages = connection.client.takesImages
          ..quiet = quiet
          ..osc = program.osc
          ..completeFiles = (prefix) => filesInFolder(cwd, prefix);
        session.addListener(() {
          if (!left) piped.look();
          program.redraw();
        });
        piped.show(shown);
        program.redraw();
      } catch (error) {
        await fail(error);
      } finally {
        if (!ready.isCompleted) ready.complete();
      }
    },
  );
  try {
    conversation?.hide();
    child?.kill();
    store.dispose();
    final connection = link;
    await Future.wait<void>([
      stdout.flush(),
      if (connection != null) connection.close(),
    ]).timeout(const Duration(milliseconds: 500));
  } on TimeoutException {
    // The terminal is already as it was.
  }
  return code;
}
