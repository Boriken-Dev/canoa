import 'dart:async';
import 'dart:convert';
import 'dart:io';
import 'package:canoa_terminal/chat.dart';
import 'package:canoa_terminal/console.dart';
import 'package:canoa_terminal/keys.dart';
import 'package:canoa_terminal/renderer.dart';
import 'package:coqui_acp/coqui_acp.dart';
import 'package:coqui_acp_chat/coqui_acp_chat.dart';

Size measure() {
  try {
    if (stdout.hasTerminal)
      return (
        columns: stdout.terminalColumns.clamp(1, 10000),
        rows: stdout.terminalLines.clamp(1, 10000),
      );
  } on StdoutException {
    // Some consoles have no size while minimized.
  }
  return (columns: 80, rows: 24);
}

Future<void> main(List<String> args) async {
  if (args.isEmpty) {
    stderr.writeln(tr('usage'));
    exitCode = 64;
    return;
  }
  final done = Completer<void>();
  Object? uncaught;
  runZonedGuarded(() => run(args, done, () => uncaught), (error, stack) {
    if (!done.isCompleted) {
      uncaught = error;
      exitCode = 1;
      done.complete();
    }
  });
  await done.future;
}

Future<void> run(
  List<String> args,
  Completer<void> done,
  Object? Function() uncaught,
) async {
  final screen = Renderer(
    stdout.write,
    measure(),
    color:
        !Platform.environment.containsKey('NO_COLOR') &&
        Platform.environment['TERM'] != 'dumb',
  );
  final store = ChatStore();
  final signals = <StreamSubscription<ProcessSignal>>[];
  Process? child;
  AcpChatConnection? link;
  StreamSubscription<Stroke>? input;
  Timer? resize;
  void Function()? restore;
  Conversation? conversation;
  Object? failure;
  Future<void>? errors;
  var tail = '';
  int? status;
  void stop([int code = 0]) {
    if (done.isCompleted) return;
    exitCode = code;
    done.complete();
  }

  void render() {
    if (done.isCompleted) return;
    final chat = conversation;
    if (chat == null) {
      screen.draw([], [
        [Span(tr('connecting'))],
      ]);
    } else {
      chat.draw();
      if (chat.session.status == ChatStatus.disconnected) stop(1);
    }
  }

  Timer? repaint;
  void schedule() {
    repaint ??= Timer(const Duration(milliseconds: 16), () {
      repaint = null;
      render();
    });
  }

  Future<void> connect() async {
    final agent = await Process.start(args.first, args.skip(1).toList());
    child = agent;
    if (done.isCompleted) {
      agent.kill();
      return;
    }
    errors = agent.stderr
        .transform(const Utf8Decoder(allowMalformed: true))
        .forEach((part) {
          tail += part;
          if (tail.length > 4096) tail = tail.substring(tail.length - 4096);
        });
    unawaited(
      agent.stdin.done.catchError((Object error) {
        failure = error;
        stop(1);
      }),
    );
    unawaited(agent.exitCode.then((_) => stop(1)));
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
    if (done.isCompleted) return;
    final session =
        store.add(title: '', agent: args.first, sessionId: opened.id, cwd: cwd)
          ..applyOpened(opened)
          ..attach(connection);
    conversation = Conversation(session, screen);
    session.addListener(() {
      if (session.pendingPermissions.isNotEmpty ||
          session.currentTurn == null) {
        render();
      } else {
        schedule();
      }
    });
    render();
  }

  try {
    restore = rawConsole();
    late final Future<void> ready;
    input = keys(consoleBytes()).listen((stroke) async {
      if (conversation?.exits(stroke.key) ??
          (stroke.key == Key.eof || stroke.key == Key.interrupt)) {
        stop();
        return;
      }
      await ready;
      if (done.isCompleted) return;
      final chat = conversation!;
      unawaited(chat.press(stroke));
      if (stroke.key == Key.text && chat.session.pendingPermissions.isEmpty) {
        schedule();
      } else {
        render();
      }
    }, onDone: () => stop());
    screen.start();
    render();
    void resized() {
      final size = measure();
      if (screen.size != size) {
        screen.size = size;
        render();
      }
    }

    signals.add(
      ProcessSignal.sigint.watch().listen((_) {
        final chat = conversation;
        if (chat == null || chat.exits(Key.interrupt)) {
          stop();
        } else {
          unawaited(chat.press((key: Key.interrupt, text: '')));
          render();
        }
      }),
    );
    if (!Platform.isWindows) {
      signals.add(ProcessSignal.sigwinch.watch().listen((_) => resized()));
      for (final signal in [ProcessSignal.sigterm, ProcessSignal.sighup]) {
        signals.add(signal.watch().listen((_) => stop()));
      }
    } else if (stdout.hasTerminal) {
      resize = Timer.periodic(
        const Duration(milliseconds: 150),
        (_) => resized(),
      );
    }
    ready = connect();
    await Future.any([ready, done.future]);
    await done.future;
  } catch (error) {
    failure = error;
    stop(1);
  } finally {
    try {
      repaint?.cancel();
      resize?.cancel();
      for (final signal in signals) {
        unawaited(signal.cancel());
      }
      // A read of standard input that is under way may never say that it ended, and nothing below may wait for it.
      await input?.cancel().timeout(
        const Duration(milliseconds: 200),
        onTimeout: () {},
      );
      try {
        if (child case final agent? when exitCode != 0) {
          // The standard streams can close before the process handle signals.
          await Future.wait([
            agent.exitCode.then((code) {
              status = code;
            }),
            if (errors != null) errors!,
          ]).timeout(const Duration(milliseconds: 200), onTimeout: () => []);
        }
        final cause = failure ?? uncaught();
        final reason = clean(tail).trim().split(RegExp(r'\s+')).join(' ');
        final why = reason.isNotEmpty
            ? reason
            : switch (cause) {
                ProcessException e => '${e.executable} · ${e.message}',
                _ when status != null && (cause == null || status != 0) => tr(
                  'exit_status',
                ).replaceFirst('{}', '$status'),
                _ => cause?.toString().split('\n').first ?? tr('closed'),
              };
        screen.draw(
          exitCode == 0
              ? []
              : [
                  [
                    Span(
                      tr(conversation == null ? 'error' : 'closed') +
                          ' · ' +
                          oneRow(why, 320),
                    ),
                  ],
                ],
          [],
        );
      } finally {
        screen.restore();
      }
    } finally {
      try {
        // Before anything is waited for: a wait that never ends would let the process end with the terminal as it is.
        restore?.call();
      } finally {
        child?.kill();
        store.dispose();
        await Future.wait(
          [stdout.flush(), if (link != null) link!.close()],
        ).timeout(const Duration(milliseconds: 500), onTimeout: () => const []);
      }
    }
  }
  exit(exitCode);
}
