import Cocoa
import FlutterMacOS

/// Starts the engine with no window: the app makes its main window in Dart (`mainWindow` in `lib/main.dart`), and may open others.
/// The app ends as that window closes, and not as the last one does, since a hot restart closes them all.
@main
class AppDelegate: FlutterAppDelegate {
  var engine: FlutterEngine?

  override func applicationDidFinishLaunching(_ notification: Notification) {
    let engine = FlutterEngine(name: "main", project: nil)
    RegisterGeneratedPlugins(registry: engine)
    engine.run(withEntrypoint: nil)
    self.engine = engine
  }

  /// A press on the icon in the Dock, which caney's plug-in shows a hidden main window for.
  override func applicationShouldHandleReopen(_ sender: NSApplication, hasVisibleWindows flag: Bool) -> Bool {
    NotificationCenter.default.post(name: Notification.Name("CaneyReopen"), object: nil)
    return true
  }

  override func applicationSupportsSecureRestorableState(_ app: NSApplication) -> Bool {
    return true
  }
}
