import 'package:window_manager/window_manager.dart';

/// The app's window as the integration tests look at it, through the native window API: what a person sees, and the close
/// button's own request.
const mainWindow = _MainWindow();

final class _MainWindow {
  const _MainWindow();

  Window get _window => WindowManager.instance.getCurrent()!;

  Future<String?> getTitle() async => _window.title;
  Future<bool> isVisible() async => _window.isVisible;
  Future<bool> isMinimized() async => _window.isMinimized;

  /// The close button.
  Future<void> close() async => _window.close();
}
