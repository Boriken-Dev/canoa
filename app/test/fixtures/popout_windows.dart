// Windows for a conversation that are only a list: what a pop-out needs of the platform, with a window that draws what the app gives
// it (a builder the test puts on screen), as the platform would have made it.
import 'dart:async';

import 'package:caney/caney.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

/// A window opened in a test: what it draws.
final class FakeWindow implements AppWindowHandle {
  FakeWindow(this.id, this.request, this.builder) : title = request.title, size = request.size;

  @override
  final String id;

  @override
  final WindowRequest request;

  /// What the window draws.
  final WidgetBuilder builder;

  @override
  String title;

  @override
  Size size;
  WindowPlace? place;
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
  bool setPlace(WindowPlace place) {
    if (isClosed) return false;
    this.place = place;
    return true;
  }

  @override
  void activate() => focused++;

  @override
  void close() {
    if (_closed.isCompleted) return;
    _closed.complete();
    request.onClosed?.call();
  }

  /// The user closing the window with its own button, which the main window learns only afterwards.
  void closeByUser() {
    if (_closed.isCompleted) return;
    _closed.complete();
    request.onClosed?.call();
  }
}

/// The platform's windows as a test has them: each draws what the app gives it.
final class FakeWindows extends AppWindowList {
  FakeWindows({this.available = true, this.draw = false, this.refusal});

  /// Why every request is refused, until a test sets it to null.
  WindowRefusal? refusal;

  @override
  final bool available;

  /// Whether [host] draws the windows beside the app, as the platform's root does.
  final bool draw;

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
            if (!window.isClosed) Expanded(child: KeyedSubtree(key: ValueKey(window.id), child: Builder(builder: window.builder))),
        ],
      ),
    );
  }

  @override
  AppWindowHandle? open(WindowRequest request) {
    if (refusal != null) return refuse(refusal!);
    if (request.placement == WindowPlacement.inline) return refuse(WindowRefusal.inline);
    if (!available) return refuse(WindowRefusal.unavailable);
    final window = FakeWindow('window-${opened.length}', request, request.builder);
    opened.add(window);
    return track(window);
  }
}

/// What a window draws, on screen.
Future<void> showLiveWindow(WidgetTester tester, FakeWindow window) async {
  await tester.pumpWidget(Builder(builder: window.builder));
  await tester.pump();
}
