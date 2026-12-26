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
  runZonedGuarded(() => run(args, done), (error, stack) {
    if (!done.isCompleted) {
      exitCode = 1;
      done.complete();
    }
  });
  await done.future;
}

Future<void> run(List<String> args, Completer<void> done) async {
  final screen = Renderer(stdout.write, measure());
  final store = ChatStore();
  final signals = <StreamSubscription<ProcessSignal>>[];
  Process? child;
  AcpChatConnection? link;
  StreamSubscription<Stroke>? input;
  Timer? resize;
  void Function()? restore;
  Conversation? conversation;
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
    unawaited(agent.stderr.drain<void>());
    unawaited(
      agent.stdin.done.catchError((Object _) {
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
        decider: decide,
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
      if (stroke.key == Key.eof ||
          stroke.key == Key.interrupt &&
              conversation?.session.currentTurn == null) {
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
        if (conversation?.session.currentTurn == null) {
          stop();
        } else {
          unawaited(conversation!.press((key: Key.interrupt, text: '')));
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
  } catch (_) {
    stop(1);
  } finally {
    try {
      repaint?.cancel();
      resize?.cancel();
      for (final signal in signals) {
        unawaited(signal.cancel());
      }
      await input?.cancel();
      try {
        screen.draw(
          exitCode == 0
              ? []
              : [
                  [Span(tr(conversation == null ? 'error' : 'closed'))],
                ],
          [],
        );
      } finally {
        screen.restore();
        await stdout.flush();
      }
    } finally {
      try {
        restore?.call();
      } finally {
        child?.kill();
        store.dispose();
        await link?.close();
      }
    }
  }
  exit(exitCode);
}
