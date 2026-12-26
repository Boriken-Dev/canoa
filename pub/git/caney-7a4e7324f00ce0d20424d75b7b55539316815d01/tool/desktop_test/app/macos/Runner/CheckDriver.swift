import Cocoa
import FlutterMacOS
import UserNotifications
import caney

/// What the app's checks (`lib/check_macos.dart`) ask of AppKit on the `caney_check/drive` channel: drags through caney's drop
/// views with a stand-in NSDraggingInfo (`tool/desktop_test/macos_native/DraggingStandIn.swift`), drag sessions that AppKit runs
/// itself, a private pasteboard, Cmd+V, closing a window as a person would, and a notification centre of its own
/// (`tool/desktop_test/macos_native/CentreStandIn.swift`) that calls caney's delegate as the centre does. Nothing of it is caney's:
/// it calls caney as AppKit and the centre do.
enum CheckDriver {
  /// The pasteboard the checks paste from; `prepareMacChecks` names it the same way.
  static let pasteboard = NSPasteboard(name: NSPasteboard.Name("caney.check.\(getpid())"))

  /// The centre caney's notices use in the checks, and the delegate the app set on it before caney's first use.
  static let centre = CentreStandIn()
  static let appsOwn = AppsOwnDelegate()

  static func useStandInCentre() {
    centre.delegate = appsOwn
    centre.presentsAdded = true
    CaneyNotices.makeCentre = { (centre, nil) }
  }

  /// The windows on their way into or out of full screen, and how long each way took in milliseconds: the style of a window says
  /// it is full screen as the animation begins, and AppKit drops a toggle asked for before it has ended.
  static var moving: [Int: Date] = [:]
  static var moves: [Int] = []

  static func watchFullScreen() {
    let centre = NotificationCenter.default
    for name in [NSWindow.willEnterFullScreenNotification, NSWindow.willExitFullScreenNotification] {
      centre.addObserver(forName: name, object: nil, queue: nil) { moving[($0.object as! NSWindow).windowNumber] = Date() }
    }
    for name in [NSWindow.didEnterFullScreenNotification, NSWindow.didExitFullScreenNotification] {
      centre.addObserver(forName: name, object: nil, queue: nil) {
        if let began = moving.removeValue(forKey: ($0.object as! NSWindow).windowNumber) {
          moves.append(Int(Date().timeIntervalSince(began) * 1000))
        }
      }
    }
  }

  static func register(_ messenger: FlutterBinaryMessenger) {
    watchFullScreen()
    let channel = FlutterMethodChannel(name: "caney_check/drive", binaryMessenger: messenger)
    channel.setMethodCallHandler { call, result in
      let arguments = call.arguments as? [String: Any] ?? [:]
      if notices(call.method, arguments, result) { return }
      switch call.method {
      case "hasDropView":
        result(dropView(arguments["view"] as! Int64) != nil)
      case "drag":
        result(drag(arguments))
      case "sessionDrag":
        sessionDrag(arguments, result)
      case "setPasteboard":
        setPasteboard(arguments)
        result(nil)
      case "pressCmdV":
        result(press(arguments["view"] as! Int64, command: arguments["command"] as? Bool ?? true))
      case "close":
        window(arguments["view"] as! Int64)?.performClose(nil)
        result(nil)
      case "windowFrame":
        result(window(arguments["view"] as! Int64).map { NSStringFromRect($0.frame) })
      case "resizeWindow":
        window(arguments["view"] as! Int64)?.setContentSize(
          NSSize(width: arguments["width"] as! Double, height: arguments["height"] as! Double))
        result(nil)
      case "zoomWindow":
        // As the Window menu's Zoom does.
        window(arguments["view"] as! Int64)?.performZoom(nil)
        result(nil)
      case "windowZoomed":
        result(window(arguments["view"] as! Int64)?.isZoomed)
      case "fullScreenMoves":
        result(["moving": moving.count, "took": moves])
      case "toggleFullScreen":
        result(toggleFullScreen(arguments["view"] as! Int64, by: arguments["by"] as! String))
      case "flutterWindows":
        result(NSApp.windows.filter { $0.isVisible && flutter(in: $0.contentViewController) != nil }.count)
      case "frontIsOurs":
        result(NSApp.isActive)
      case "end":
        pasteboard.releaseGlobally()
        result(nil)
      default:
        result(FlutterMethodNotImplemented)
      }
    }
  }

  /// The calls of the notice checks; false for another call. A notice is named by its id, made caney's identifier here, or by
  /// `identifier` for one of the app's own.
  static func notices(_ method: String, _ arguments: [String: Any], _ result: @escaping FlutterResult) -> Bool {
    func identifier() -> String {
      arguments["identifier"] as? String ?? CaneyNotices.prefix + (arguments["id"] as! String)
    }
    switch method {
    case "centreCalls": result(centre.callsNow())
    case "centreReset":
      centre.reset()
      result(nil)
    case "centreStatus":
      centre.status = arguments["status"] as! Int
      result(nil)
    case "presented": result(centre.presentedNow(identifier()).map { Int($0) } ?? -1)
    case "presentOther":
      centre.present(CentreStandIn.request(identifier())) { options in
        DispatchQueue.main.async { result(Int(options)) }
      }
    case "respond":
      let action =
        arguments["dismiss"] as? Bool == true ? UNNotificationDismissActionIdentifier : UNNotificationDefaultActionIdentifier
      centre.respond(identifier(), action: action) { DispatchQueue.main.async { result(true) } }
    case "delegateIsCaneys": result(centre.delegate is CaneyNotices)
    case "appsOwnHeard": result(appsOwn.heard)
    case "becomeActive":
      NotificationCenter.default.post(name: NSApplication.didBecomeActiveNotification, object: NSApp)
      result(nil)
    case "windowState":
      guard let window = window(arguments["view"] as! Int64) else {
        result(nil)
        return true
      }
      result([
        "miniaturized": window.isMiniaturized, "key": window.isKeyWindow, "main": window.isMainWindow,
        "visible": window.isVisible, "active": NSApp.isActive,
      ])
    case "miniaturize":
      window(arguments["view"] as! Int64)?.miniaturize(nil)
      result(nil)
    case "hide":
      NSApp.hide(nil)
      result(nil)
    case "delivered":
      // The real centre's, for the check a person answers.
      UNUserNotificationCenter.current().getDeliveredNotifications { delivered in
        DispatchQueue.main.async { result(delivered.map { $0.request.identifier }) }
      }
    case "front":
      NSApp.activate(ignoringOtherApps: true)
      window(arguments["view"] as! Int64)?.makeKeyAndOrderFront(nil)
      result(nil)
    default: return false
    }
    return true
  }

  /// The first attached Flutter view controller in [controller] or its children whose view is [viewId] (any when nil).
  static func flutter(in controller: NSViewController?, viewId: Int64? = nil) -> FlutterViewController? {
    guard let controller = controller else { return nil }
    // A window closed is still listed while something holds it (AppKit's drag does), its controller detached: asking that one
    // for its view throws, and the call would never be answered.
    if let flutter = controller as? FlutterViewController, flutter.attached(),
      viewId == nil || flutter.viewIdentifier == viewId
    {
      return flutter
    }
    return controller.children.lazy.compactMap { flutter(in: $0, viewId: viewId) }.first
  }

  static func controller(_ viewId: Int64) -> FlutterViewController? {
    NSApp.windows.lazy.compactMap { flutter(in: $0.contentViewController, viewId: viewId) }.first
  }

  static func window(_ viewId: Int64) -> NSWindow? { controller(viewId)?.view.window }

  static func dropView(_ viewId: Int64) -> NSView? {
    controller(viewId)?.view.subviews.first { NSStringFromClass(type(of: $0)).contains("CaneyDropView") }
  }

  /// Full screen as a person asks for it: by the item of the app's View menu, with the window in front, or by the window's green
  /// button. Answers `done` when it was pressed, else why it could not be.
  static func toggleFullScreen(_ viewId: Int64, by: String) -> String {
    guard let window = window(viewId) else { return "no window" }
    NSApp.activate(ignoringOtherApps: true)
    window.makeKeyAndOrderFront(nil)
    if by == "button" {
      guard let button = window.standardWindowButton(.zoomButton) else { return "no green button" }
      guard button.isEnabled else { return "the green button is off" }
      button.performClick(nil)
      return "done"
    }
    for menu in (NSApp.mainMenu?.items ?? []).compactMap({ $0.submenu }) {
      guard let at = menu.items.firstIndex(where: { $0.action == #selector(NSWindow.toggleFullScreen(_:)) }) else { continue }
      menu.update()
      guard menu.items[at].isEnabled else { return "the menu's item is off" }
      menu.performActionForItem(at: at)
      return "done"
    }
    return "no menu item"
  }

  /// Steps of one drag over the view: each `[kind, x, y, operations]` with kind 0 enter, 1 over, 2 exit, 3 drop, x and y logical
  /// pixels from the view's top left, operations 1 copy, 2 move. What the pasteboard holds: `paths`, or `promised`. Each step's
  /// answer: the operation's raw value, or 1 and 0 for a drop taken or not; -1 when there is no drop view.
  static func drag(_ arguments: [String: Any]) -> [Int] {
    let viewId = arguments["view"] as! Int64
    guard let view = dropView(viewId), let host = view.superview, let window = host.window else {
      return [-1]
    }
    let board = NSPasteboard(name: NSPasteboard.Name("caney.check.drag.\(getpid())"))
    board.clearContents()
    if arguments["promised"] as? Bool == true {
      let type = NSPasteboard.PasteboardType(NSFilePromiseReceiver.readableDraggedTypes.first!)
      board.declareTypes([type], owner: nil)
      board.setData(Data([1]), forType: type)
    } else {
      let paths = arguments["paths"] as? [String] ?? []
      board.writeObjects(paths.map { URL(fileURLWithPath: $0) as NSURL })
    }
    defer { board.releaseGlobally() }
    let destination = view as NSDraggingDestination
    var answers: [Int] = []
    for step in arguments["steps"] as! [[Double]] {
      let y = host.isFlipped ? step[2] : host.bounds.height - step[2]
      let info = DraggingStandIn(
        window: window, location: host.convert(NSPoint(x: step[1], y: y), to: nil),
        operations: step[3] == 2 ? [.move] : [.copy, .move, .link, .generic], pasteboard: board)
      switch Int(step[0]) {
      case 0: answers.append(Int(destination.draggingEntered?(info).rawValue ?? 999))
      case 1: answers.append(Int(destination.draggingUpdated?(info).rawValue ?? 999))
      case 2:
        destination.draggingExited?(info)
        answers.append(0)
      default:
        let prepared = destination.prepareForDragOperation?(info) ?? false
        answers.append(prepared && destination.performDragOperation?(info) == true ? 1 : 0)
      }
    }
    return answers
  }

  /// Fills the private pasteboard: `paths` as file URLs, `text`, `png` (bytes), and `tiff` (made of `png`).
  static func setPasteboard(_ arguments: [String: Any]) {
    pasteboard.clearContents()
    if let paths = arguments["paths"] as? [String] {
      pasteboard.writeObjects(paths.map { URL(fileURLWithPath: $0) as NSURL })
    }
    if let text = arguments["text"] as? String { pasteboard.setString(text, forType: .string) }
    if let png = (arguments["png"] as? FlutterStandardTypedData)?.data {
      if arguments["tiff"] as? Bool == true {
        pasteboard.setData(NSBitmapImageRep(data: png)!.tiffRepresentation!, forType: .tiff)
      } else {
        pasteboard.setData(png, forType: .png)
      }
    }
  }

  /// Cmd+V (or Ctrl+V with `command` false) as key events of the view's window, made its key window first.
  static func press(_ viewId: Int64, command: Bool) -> Bool {
    guard let window = window(viewId) else { return false }
    NSApp.activate(ignoringOtherApps: true)
    window.makeKeyAndOrderFront(nil)
    // With the left key's device bit (NX_DEVICELCMDKEYMASK, NX_DEVICELCTLKEYMASK), as a keyboard sends it: the engine takes a
    // modifier as pressed from that bit, not from .command or .control.
    let flags: NSEvent.ModifierFlags =
      command ? [.command, NSEvent.ModifierFlags(rawValue: 0x8)] : [.control, NSEvent.ModifierFlags(rawValue: 0x1)]
    let modifierKey: UInt16 = command ? 55 : 59
    func event(_ type: NSEvent.EventType, _ flags: NSEvent.ModifierFlags, _ key: UInt16, _ text: String)
      -> NSEvent
    {
      if type == .flagsChanged {
        return NSEvent.keyEvent(
          with: type, location: .zero, modifierFlags: flags, timestamp: ProcessInfo.processInfo.systemUptime,
          windowNumber: window.windowNumber, context: nil, characters: "", charactersIgnoringModifiers: "",
          isARepeat: false, keyCode: key)!
      }
      return NSEvent.keyEvent(
        with: type, location: .zero, modifierFlags: flags, timestamp: ProcessInfo.processInfo.systemUptime,
        windowNumber: window.windowNumber, context: nil, characters: text, charactersIgnoringModifiers: "v",
        isARepeat: false, keyCode: key)!
    }
    let character = command ? "v" : "\u{16}"
    for next in [
      event(.flagsChanged, flags, modifierKey, ""), event(.keyDown, flags, 9, character),
      event(.keyUp, flags, 9, character), event(.flagsChanged, [], modifierKey, ""),
    ] {
      NSApp.postEvent(next, atStart: false)
    }
    return true
  }

  /// A drag session AppKit runs itself, from a small window of the driver's to a point of the view `x`, `y` (logical pixels from
  /// its top left), carrying file URLs of `paths`: AppKit finds the destination and calls it, and reads the files from the
  /// session's own pasteboard. macOS takes no pointer event from a program without the person's leave (CGEventPost needs
  /// Accessibility), so the pointer is placed (CGWarpMouseCursorPosition, which posts no event) and the session's mouse-dragged
  /// and mouse-up events are posted to this app's own queue, where AppKit's drag reads them. Answers the operation the session
  /// ended with (1 copy, 0 none), or -1 when there is no such view or the session did not end in 10 seconds. The pointer is put
  /// back. The source offers nothing to another application, so a session that strays never gives it the files (Finder's desktop
  /// would copy them); one that ends anywhere but over the target answers -2.
  static func sessionDrag(_ arguments: [String: Any], _ result: @escaping FlutterResult) {
    guard let target = window(arguments["view"] as! Int64), let host = controller(arguments["view"] as! Int64)?.view
    else {
      result(-1)
      return
    }
    let x = arguments["x"] as! Double
    let yDown = arguments["y"] as! Double
    let paths = arguments["paths"] as? [String] ?? []
    let screen = target.screen ?? NSScreen.screens[0]
    let screenHeight = NSScreen.screens[0].frame.height
    let destination = target.convertPoint(
      toScreen: host.convert(NSPoint(x: x, y: host.isFlipped ? yDown : host.bounds.height - yDown), to: nil))
    // The source sits in a corner of the screen away from the destination.
    let visible = screen.visibleFrame
    let size = NSSize(width: 120, height: 80)
    let origin =
      destination.x > visible.midX
      ? NSPoint(x: visible.minX + 20, y: visible.minY + 20) : NSPoint(x: visible.maxX - size.width - 20, y: visible.minY + 20)
    let window = NSWindow(
      contentRect: NSRect(origin: origin, size: size), styleMask: [.titled], backing: .buffered, defer: false)
    window.isReleasedWhenClosed = false
    let source = SessionSource(frame: NSRect(origin: .zero, size: size))
    window.contentView!.addSubview(source)
    NSApp.activate(ignoringOtherApps: true)
    window.orderFront(nil)
    target.makeKeyAndOrderFront(nil)

    let before = NSEvent.mouseLocation
    func warp(_ point: NSPoint) { CGWarpMouseCursorPosition(CGPoint(x: point.x, y: screenHeight - point.y)) }
    func event(_ type: NSEvent.EventType, _ point: NSPoint) -> NSEvent {
      NSEvent.mouseEvent(
        with: type, location: window.convertPoint(fromScreen: point), modifierFlags: [],
        timestamp: ProcessInfo.processInfo.systemUptime, windowNumber: window.windowNumber, context: nil, eventNumber: 0,
        clickCount: 1, pressure: type == .leftMouseUp ? 0 : 1)!
    }
    var answered = false
    var ended = false
    func answer(_ value: Int) {
      guard !answered else { return }
      answered = true
      warp(before)
      window.close()
      result(value)
    }
    source.ended = { operation, point in
      ended = true
      // A session that ended anywhere but over the target is told apart (-2). Answered once AppKit is out of its drag.
      let onTarget = NSWindow.windowNumber(at: point, belowWindowWithWindowNumber: 0) == target.windowNumber
      DispatchQueue.main.async { answer(onTarget ? (operation.contains(.copy) ? 1 : 0) : -2) }
    }
    let start = window.convertPoint(toScreen: NSPoint(x: size.width / 2, y: size.height / 2))
    let items = paths.map { path -> NSDraggingItem in
      let item = NSDraggingItem(pasteboardWriter: URL(fileURLWithPath: path) as NSURL)
      item.setDraggingFrame(NSRect(x: size.width / 2 - 8, y: size.height / 2 - 8, width: 16, height: 16), contents: nil)
      return item
    }
    // Each event is posted only while this session runs: one left in the queue would end the next session.
    func post(_ type: NSEvent.EventType, _ point: NSPoint) {
      if !ended { NSApp.postEvent(event(type, point), atStart: false) }
    }
    // The drop must land on the target and nowhere else: the session is begun only once the window server has the target in
    // front at that point, and released over the source window, which takes nothing, when it has not within 2 seconds.
    let inFront = { NSWindow.windowNumber(at: destination, belowWindowWithWindowNumber: 0) == target.windowNumber }
    func begin(_ tries: Int) {
      guard inFront() || tries == 0 else {
        DispatchQueue.main.asyncAfter(deadline: .now() + 0.1) { begin(tries - 1) }
        return
      }
      let release = inFront() ? destination : start
      NSApp.discardEvents(matching: [.leftMouseDown, .leftMouseDragged, .leftMouseUp], before: nil)
      warp(start)
      let session = source.beginDraggingSession(with: items, event: event(.leftMouseDown, start), source: source)
      session.animatesToStartingPositionsOnCancelOrFail = false
      DispatchQueue.main.asyncAfter(deadline: .now() + 0.3) {
        if !ended { warp(release) }
        post(.leftMouseDragged, release)
        // Held over the point for a while, as a person's hand is, before letting go.
        DispatchQueue.main.asyncAfter(deadline: .now() + 1) {
          post(.leftMouseDragged, release)
          post(.leftMouseUp, release)
        }
      }
      // A session that has not ended is let go over its source, which takes nothing.
      DispatchQueue.main.asyncAfter(deadline: .now() + 8) {
        if !ended { warp(start) }
        post(.leftMouseUp, start)
        DispatchQueue.main.asyncAfter(deadline: .now() + 1) { answer(-1) }
      }
    }
    begin(20)
  }
}

/// The view a session drag starts from: it offers a copy within this app and nothing to another, and tells how and where the
/// session ended.
final class SessionSource: NSView, NSDraggingSource {
  var ended: ((NSDragOperation, NSPoint) -> Void)?

  func draggingSession(_ session: NSDraggingSession, sourceOperationMaskFor context: NSDraggingContext)
    -> NSDragOperation
  {
    context == .withinApplication ? .copy : []
  }

  func draggingSession(_ session: NSDraggingSession, endedAt screenPoint: NSPoint, operation: NSDragOperation) {
    ended?(operation, screenPoint)
  }
}
