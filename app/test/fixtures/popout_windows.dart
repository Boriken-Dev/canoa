// Windows for a conversation that are only a list: what a pop-out needs of the platform, with a window that is another page (a link
// whose far end the test puts on screen) or a window of the engine itself (a builder the test puts on screen), as the platform
// would have made it.
// Windows for a conversation that are only a list: what a pop-out needs of the platform, with a window that is a second copy of the
// app (a link whose far end the test puts on screen) or a window of the engine itself (a builder the test puts on screen), as the
// platform would have made it.
import 'dart:async';

import 'package:caney/caney.dart';
import 'package:canoa/popout/link_stream.dart';
import 'package:canoa/popout/popout_app.dart';
import 'package:canoa/popout/popout_conversation.dart';
import 'package:canoa/popout/popout_hub.dart';
import 'package:canoa/popout/popout_launch.dart';
import 'package:coqui_acp_chat/experimental.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

/// A window opened in a test: the main window's end of its link when it is a second copy of the app, and the end the window's own app
/// attaches by; or, for a window of the engine, what it draws.
final class FakeWindow implements AppWindowHandle {
  FakeWindow(this.id, this.request, this.link, this.far, this.builder) : title = request.title, size = request.size;

  /// What the window was asked to show in place of a conversation, when it is a second copy of the app.
  PopoutItem? get item => PopoutLaunch.of(WindowLaunch.of(request, id)).item;

  @override
  final String id;

  @override
  final WindowRequest request;

  @override
  final WindowLink? link;

  /// The window's end of the link, as the chat reads it; null for a window of the engine.
  final ChatViewLink? far;

  /// What a window of the engine draws; null for a window that is a second copy of the app.
  final WidgetBuilder? builder;

  @override
  String title;

  @override
  Size size;
  final _closed = Completer<void>();
  int focused = 0;

  @override
  WindowPlacement get placement => WindowPlacement.window;

  @override
  Future<void> get closed => _closed.future;

  @override
  bool get isClosed => _closed.isCompleted;

  @override
  void setTitle(String title) => this.title = title;

  @override
  void setSize(Size size) => this.size = size;

  @override
  void activate() => focused++;

  @override
  void close() {
    if (_closed.isCompleted) return;
    _closed.complete();
    request.onClosed?.call();
    unawaited(link?.close());
  }

  /// The user closing the window with its own button, which the main window learns only afterwards.
  void closeByUser() {
    if (_closed.isCompleted) return;
    _closed.complete();
    request.onClosed?.call();
  }
}

/// The platform's windows as a test has them. With [sameEngine] a window draws what the app gives it, as the platform's own windows
/// do; without, it is a second copy of the app, linked in memory.
final class FakeWindows extends AppWindowList {
  FakeWindows({this.available = true, this.sameEngine = false, this.draw = false});

  @override
  final bool available;
  final bool sameEngine;

  /// Whether [host] draws the windows of the engine beside the app, as the platform's root does.
  final bool draw;

  @override
  bool get drawsWidgets => available && sameEngine;
  final opened = <FakeWindow>[];

  /// What [host] was asked to draw beside.
  int hosted = 0;

  @override
  Widget host(Widget app) {
    hosted++;
    if (!draw) return app;
    return ListenableBuilder(
      listenable: this,
      builder: (context, _) => Row(
        textDirection: TextDirection.ltr,
        children: [
          Expanded(flex: 2, child: app),
          for (final window in opened)
            if (!window.isClosed && window.builder != null) Expanded(child: Builder(builder: window.builder!)),
        ],
      ),
    );
  }

  @override
  AppWindowHandle? open(WindowRequest request) {
    if (request.placement == WindowPlacement.inline) return refuse(WindowRefusal.inline);
    if (!available) return refuse(WindowRefusal.unavailable);
    final id = 'window-${opened.length}';
    final FakeWindow window;
    if (sameEngine) {
      window = FakeWindow(id, request, null, null, request.builder);
    } else {
      final (owner, far) = MemoryWindowLink.pair();
      window = FakeWindow(id, request, owner, WindowViewLink(far), null);
    }
    opened.add(window);
    return track(window);
  }
}

/// The worker's windows, in memory: what the panel asks for and the window ids the browser reports gone.
final class FakeWindowBackend implements WindowBackend {
  FakeWindowBackend({this.client = 'panel'});

  @override
  final String client;
  final opened = <({WindowLaunch launch, Size size, int windowId})>[];
  final calls = <String>[];
  final _gone = StreamController<int>.broadcast();
  String? refuse;
  var _next = 40;

  @override
  Future<int> open(WindowLaunch launch, Size size) async {
    if (refuse != null) throw StateError(refuse!);
    final windowId = _next++;
    opened.add((launch: launch, size: size, windowId: windowId));
    return windowId;
  }

  @override
  Future<void> focus(String link) async => calls.add('focus $link');

  @override
  Future<void> close(String link) async => calls.add('close $link');

  @override
  Stream<int> get closed => _gone.stream;

  void goneByUser(int windowId) => _gone.add(windowId);
}

/// The app of [window] on screen as its own program would show it: attached to the conversation by [clientId].
Future<ChatSessionView> showWindow(WidgetTester tester, FakeWindow window, {String clientId = 'window-1', Widget Function(Widget app)? around}) async {
  final view = await tester.runAsync(() => ChatSessionView.attach(window.far!, clientId: clientId, name: 'the pop-out window')) as ChatSessionView;
  final app = PopoutApp(launch: PopoutLaunch(link: 'test', title: window.title, density: 'verbose'), conversation: LinkedConversation(view), onClose: window.closeByUser);
  await tester.pumpWidget(around == null ? app : around(app));
  await tester.pump();
  return view;
}

/// What a window of the engine draws, on screen.
Future<void> showLiveWindow(WidgetTester tester, FakeWindow window) async {
  await tester.pumpWidget(Builder(builder: window.builder!));
  await tester.pump();
}
