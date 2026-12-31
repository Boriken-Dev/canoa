// ignore_for_file: implementation_imports
import 'dart:ffi';
import 'dart:io' show Platform;
import 'dart:ui' show PlatformDispatcher;

import 'package:caney/src/files/macos_plugin.dart' show macWindowOfView;
import 'package:caney/src/windows/gtk_windows.dart';

/// The window titled [title], of the view [view], as the system has it.
abstract interface class LifeWindow {
  factory LifeWindow(String title, int view) => Platform.isWindows
      ? _Win32(title)
      : Platform.isMacOS
      ? _Mac(view)
      : _Gtk(view);

  /// Whether it is on the screen or among the running programs.
  bool get visible;

  /// Whether it is minimised; null where the system does not say.
  bool? get minimized;

  bool get maximized;

  /// Whether it can be seen; asked on macOS alone, where a window may be on the screen with an alpha of 0.
  bool get opaque;

  /// Takes it from the running programs back to the screen, as the person does.
  void restore();

  /// Whether it has the keyboard.
  bool get inFront;

  /// Closes it as the person does.
  void close();

  /// Minimises it as the person does with the title bar's button.
  void minimizeAsPerson();

  /// Minimises it by `ShowWindow`, on Windows alone.
  void minimizeAsProgram();

  void maximize();
}

final class _Win32 implements LifeWindow {
  _Win32(String title) {
    final text = _alloc((title.length + 1) * 2);
    text.asTypedList(title.length + 1)
      ..setAll(0, title.codeUnits)
      ..[title.length] = 0;
    _window = _find(nullptr, text);
  }

  static final _user32 = DynamicLibrary.open('user32.dll');
  static final _alloc = DynamicLibrary.open('ole32.dll')
      .lookupFunction<
        Pointer<Uint16> Function(IntPtr),
        Pointer<Uint16> Function(int)
      >('CoTaskMemAlloc');
  static final _find = _user32
      .lookupFunction<
        IntPtr Function(Pointer<Uint16>, Pointer<Uint16>),
        int Function(Pointer<Uint16>, Pointer<Uint16>)
      >('FindWindowW');
  static final _visible = _user32
      .lookupFunction<Int32 Function(IntPtr), int Function(int)>(
        'IsWindowVisible',
      );
  static final _foreground = _user32
      .lookupFunction<IntPtr Function(), int Function()>('GetForegroundWindow');
  static final _iconic = _user32
      .lookupFunction<Int32 Function(IntPtr), int Function(int)>('IsIconic');
  static final _zoomed = _user32
      .lookupFunction<Int32 Function(IntPtr), int Function(int)>('IsZoomed');
  static final _showWindow = _user32
      .lookupFunction<Int32 Function(IntPtr, Int32), int Function(int, int)>(
        'ShowWindow',
      );
  static final _post = _user32
      .lookupFunction<
        Int32 Function(IntPtr, Uint32, IntPtr, IntPtr),
        int Function(int, int, int, int)
      >('PostMessageW');

  late final int _window;

  @override
  bool get visible => _visible(_window) != 0;

  @override
  bool get minimized => _iconic(_window) != 0;

  @override
  bool get maximized => _zoomed(_window) != 0;

  @override
  bool get opaque => true;

  // SW_RESTORE.
  @override
  void restore() => _showWindow(_window, 9);

  @override
  bool get inFront => _foreground() == _window;

  @override
  void close() => _post(_window, 0x0010, 0, 0);

  // WM_SYSCOMMAND, SC_MINIMIZE.
  @override
  void minimizeAsPerson() => _post(_window, 0x0112, 0xF020, 0);

  // SW_MINIMIZE, SW_MAXIMIZE.
  @override
  void minimizeAsProgram() => _showWindow(_window, 6);

  @override
  void maximize() => _showWindow(_window, 3);
}

final class _Gtk implements LifeWindow {
  _Gtk(int view)
    : _window = _gtk.windowForView(
        PlatformDispatcher.instance.engineId!,
        view,
      )!;

  static final _gtk = GtkWindows.load()!;
  static void Function(Pointer<Void>) _call(String name) =>
      DynamicLibrary.process().lookupFunction<
        Void Function(Pointer<Void>),
        void Function(Pointer<Void>)
      >(name);
  static final _close = _call('gtk_window_close');
  static final _maximize = _call('gtk_window_maximize');
  static final _isMaximized = DynamicLibrary.process()
      .lookupFunction<
        Int32 Function(Pointer<Void>),
        int Function(Pointer<Void>)
      >('gtk_window_is_maximized');
  static final _gdkWindow = DynamicLibrary.process()
      .lookupFunction<
        Pointer<Void> Function(Pointer<Void>),
        Pointer<Void> Function(Pointer<Void>)
      >('gtk_widget_get_window');
  static final _state = DynamicLibrary.process()
      .lookupFunction<
        Int32 Function(Pointer<Void>),
        int Function(Pointer<Void>)
      >('gdk_window_get_state');

  final Pointer<Void> _window;

  @override
  bool get visible => _gtk.isVisible(_window);

  // GDK_WINDOW_STATE_ICONIFIED, which only X11 sets.
  @override
  bool? get minimized =>
      Platform.environment['GDK_BACKEND'] == 'x11' ||
          Platform.environment['WAYLAND_DISPLAY'] == null
      ? _state(_gdkWindow(_window)) & 2 != 0
      : null;

  @override
  bool get maximized => _isMaximized(_window) != 0;

  @override
  bool get opaque => true;

  @override
  void restore() => throw UnsupportedError('Only asked on Windows.');

  @override
  bool get inFront => _gtk.isActive(_window);

  @override
  void close() => _close(_window);

  // What a window manager's own button asks of it is what this asks of it.
  @override
  void minimizeAsPerson() => _gtk.iconify(_window);

  @override
  void minimizeAsProgram() => throw UnsupportedError('Only asked on Windows.');

  @override
  void maximize() => _maximize(_window);
}

/// The `NSWindow`, asked through the Objective-C runtime.
final class _Mac implements LifeWindow {
  _Mac(int view) : _window = Pointer.fromAddress(macWindowOfView(view));

  static final _process = DynamicLibrary.process();
  static final _malloc = _process
      .lookupFunction<
        Pointer<Uint8> Function(IntPtr),
        Pointer<Uint8> Function(int)
      >('malloc');
  static final _register = _process
      .lookupFunction<
        Pointer<Void> Function(Pointer<Uint8>),
        Pointer<Void> Function(Pointer<Uint8>)
      >('sel_registerName');
  static final _ask = _process
      .lookupFunction<
        Uint8 Function(Pointer<Void>, Pointer<Void>),
        int Function(Pointer<Void>, Pointer<Void>)
      >('objc_msgSend');
  static final _number = _process
      .lookupFunction<
        Double Function(Pointer<Void>, Pointer<Void>),
        double Function(Pointer<Void>, Pointer<Void>)
      >('objc_msgSend');
  static final _tell = _process
      .lookupFunction<
        Void Function(Pointer<Void>, Pointer<Void>, Pointer<Void>),
        void Function(Pointer<Void>, Pointer<Void>, Pointer<Void>)
      >('objc_msgSend');

  final Pointer<Void> _window;

  // A selector's name is asked for a few times a run, and not given back.
  static Pointer<Void> _selector(String name) {
    final text = _malloc(name.length + 1);
    text.asTypedList(name.length + 1)
      ..setAll(0, name.codeUnits)
      ..[name.length] = 0;
    return _register(text);
  }

  bool _is(String name) => _ask(_window, _selector(name)) != 0;

  void _do(String name) => _tell(_window, _selector(name), nullptr);

  // A minimised window is not "visible" to AppKit.
  @override
  bool get visible => _is('isVisible') || _is('isMiniaturized');

  @override
  bool get minimized => _is('isMiniaturized');

  @override
  bool get maximized => _is('isZoomed');

  @override
  bool get opaque => _number(_window, _selector('alphaValue')) == 1;

  @override
  void restore() => _do('deminiaturize:');

  @override
  bool get inFront => _is('isKeyWindow');

  @override
  void close() => _do('performClose:');

  @override
  void minimizeAsPerson() => _do('performMiniaturize:');

  @override
  void minimizeAsProgram() => throw UnsupportedError('Only asked on Windows.');

  @override
  void maximize() => _do('performZoom:');
}
