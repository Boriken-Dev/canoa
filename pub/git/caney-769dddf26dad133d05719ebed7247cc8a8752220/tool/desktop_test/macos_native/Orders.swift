// The rare orders of caney's main window, icon in the menu bar and quick window (macos/caney/Sources/caney/Caney{MainWindow,Tray,QuickWindow}.swift),
// made to happen by calling them as the plug-in does, with nothing of Flutter's. It opens windows and the icon's menu, and puts Finder in front.
import AppKit

// The app's events, for [seconds] or until [done].
@discardableResult
private func turn(_ seconds: Double, until done: () -> Bool = { false }) -> Bool {
  let end = Date().addingTimeInterval(seconds)
  repeat {
    if done() { return true }
    if let event = app.nextEvent(matching: .any, until: Date().addingTimeInterval(0.01), inMode: .default, dequeue: true) {
      app.sendEvent(event)
    }
  } while Date() < end
  return done()
}

// A window as a slow Mac may have it: asked back from the Dock it is on the screen at once and says that it is not minimised, and AppKit
// shows it once more [late] seconds later, and only then says that it is back. The Macs these were run on say both at once.
private final class LateWindow: NSWindow {
  var inDock = false
  var late = 4.0

  override var isMiniaturized: Bool { inDock }

  override func miniaturize(_ sender: Any?) {
    inDock = true
    orderOut(nil)
  }

  override func deminiaturize(_ sender: Any?) {
    inDock = false
    orderFront(nil)
    DispatchQueue.main.asyncAfter(deadline: .now() + late) {
      self.orderFront(nil)
      NotificationCenter.default.post(name: NSWindow.didDeminiaturizeNotification, object: self)
    }
  }
}

private let frame = NSRect(x: 300, y: 300, width: 360, height: 240)
private let style: NSWindow.StyleMask = [.titled, .closable, .miniaturizable]

private func made<Kind: NSWindow>(_ window: Kind) -> Kind {
  window.isReleasedWhenClosed = false
  return window
}

private func plainWindow() -> NSWindow { made(NSWindow(contentRect: frame, styleMask: style, backing: .buffered, defer: false)) }

private func state(_ window: NSWindow) -> String {
  "visible: \(window.isVisible), minimised: \(window.isMiniaturized), alpha: \(window.alphaValue)"
}

private func away(_ window: NSWindow) -> Bool { !window.isVisible && !window.isMiniaturized }

private func checkMainWindow() {
  let main = CaneyMainWindow(wanted: {})

  // One in the Dock, as AppKit itself brings it back.
  func docked() -> NSWindow {
    let it = plainWindow()
    it.makeKeyAndOrderFront(nil)
    turn(0.5)
    it.miniaturize(nil)
    turn(20) { it.isMiniaturized }
    turn(2)
    return it
  }
  // What was done with it has to hold past the return, which AppKit may bring a second time a while after the first.
  let orders: [(String, Bool, (NSWindow) -> Void)] = [
    ("hidden while minimised", false, { main.hide($0) }),
    (
      "hidden while minimised and hidden again at once", false,
      {
        main.hide($0)
        main.hide($0)
      }
    ),
    (
      "hidden while minimised, shown and hidden at once", false,
      {
        main.hide($0)
        main.show($0)
        main.hide($0)
      }
    ),
    (
      "shown from the Dock and hidden at once", false,
      {
        main.show($0)
        main.hide($0)
      }
    ),
    (
      "raised from the Dock and hidden at once", false,
      {
        main.raise($0) { _ in }
        main.hide($0)
      }
    ),
    (
      "hidden while minimised and shown at once", true,
      {
        main.hide($0)
        main.show($0)
      }
    ),
    ("shown from the Dock", true, { main.show($0) }),
  ]
  for (name, shown, order) in orders {
    let it = docked()
    order(it)
    turn(8)
    if shown {
      check("a window \(name) is there, with the keyboard", it.isVisible && !it.isMiniaturized && it.alphaValue == 1 && it.isKeyWindow, "\(state(it)), key: \(it.isKeyWindow), the app active: \(app.isActive)")
    } else {
      check("a window \(name) stays away", away(it) && it.alphaValue == 1, state(it))
      main.show(it)
      turn(2)
      check("... and is shown after that", it.isVisible && !it.isMiniaturized && it.alphaValue == 1, state(it))
    }
    // Hidden once it is there, it stays away too.
    main.hide(it)
    turn(4)
    check("... and hidden then, it goes", away(it), state(it))
    it.close()
  }

  // What this Mac was not seen to do.
  func late(_ seconds: Double) -> LateWindow {
    let it = made(LateWindow(contentRect: frame, styleMask: style, backing: .buffered, defer: false))
    it.late = seconds
    it.orderFront(nil)
    turn(0.3)
    it.miniaturize(nil)
    return it
  }
  var it = late(4)
  main.hide(it)
  turn(6)
  check("one that AppKit is done with after the patience is over stays away", !it.isVisible, state(it))
  it.close()

  it = late(2)
  main.hide(it)
  turn(0.5)
  main.show(it)
  turn(1.8)
  main.minimize(it)
  turn(0.2)
  main.hide(it)
  turn(5)
  check("the patience with an earlier hide cuts no later one short", !it.isVisible && it.alphaValue == 1, state(it))
  it.close()

  it = late(30)
  main.hide(it)
  turn(4)
  check("one that AppKit says nothing of is taken off the screen, seen through", !it.isVisible && it.alphaValue == 0, state(it))
  main.minimize(it)
  turn(0.5)
  check("... and can be minimised then", it.isMiniaturized && it.alphaValue == 1, state(it))
  it.close()
}

private func checkTray() {
  var calls: [String] = []
  var answers: [(Any?) -> Void] = []
  let tray = CaneyTray(send: { method, _, answer in
    calls.append(method)
    if method == "menu" { answers.append(answer) }
  })
  let lines: [[String: Any]] = [["id": 1, "label": "caney native check"]]

  var menus = 0
  var menu: NSMenu?
  // Done inside the menu's own turn of the run loop.
  var whileOpen: (() -> Void)?
  var closedByUs = false
  func later(_ seconds: Double, _ work: @escaping () -> Void) {
    RunLoop.main.add(Timer(timeInterval: seconds, repeats: false) { _ in work() }, forMode: .common)
  }
  let centre = NotificationCenter.default
  let began = centre.addObserver(forName: NSMenu.didBeginTrackingNotification, object: nil, queue: nil) { news in
    menus += 1
    let this = news.object as? NSMenu
    menu = this
    later(0.3) { whileOpen?(); whileOpen = nil }
    later(1.5) {
      if menu != nil && menu === this {
        closedByUs = true
        this?.cancelTracking()
      }
    }
  }
  let ended = centre.addObserver(forName: NSMenu.didEndTrackingNotification, object: nil, queue: nil) { _ in menu = nil }
  defer {
    centre.removeObserver(began)
    centre.removeObserver(ended)
  }

  func item() -> NSStatusItem? { Mirror(reflecting: tray).children.first { $0.label == "item" }?.value as? NSStatusItem }
  func start() {
    tray.show(["tooltip": "caney native check", "opens": false, "pictures": []])
    turn(0.3)
    calls = []
    answers = []
    menus = 0
    closedByUs = false
  }
  func said() -> String { "menus: \(menus), calls: \(calls), a menu left on the icon: \(item()?.menu != nil), closed by the check: \(closedByUs)" }

  start()
  item()?.button?.performClick(nil)
  item()?.button?.performClick(nil)
  answers.forEach { $0(lines) }
  turn(4)
  check("two clicks before the menu opens open it once", menus == 1 && calls == ["menu", "menu"] && item()?.menu == nil, said())

  start()
  item()?.button?.performClick(nil)
  item()?.button?.performClick(nil)
  whileOpen = { answers.last?(lines) }
  answers.first?(lines)
  turn(4)
  check("an answer that comes while the menu is open puts none on the icon", menus == 1 && item()?.menu == nil, said())

  start()
  item()?.button?.performClick(nil)
  answers.first?(lines)
  tray.remove()
  turn(3)
  check("an icon taken away before its menu opens opens none", menus == 0, said())

  start()
  item()?.button?.performClick(nil)
  whileOpen = { tray.remove() }
  answers.first?(lines)
  turn(4)
  check("an icon taken away with its menu open closes it", menus == 1 && menu == nil && !closedByUs, said())
  tray.remove()
}

private func checkQuickWindow() {
  guard let finder = NSRunningApplication.runningApplications(withBundleIdentifier: "com.apple.finder").first else {
    return check("Finder runs, to be the program in front", false)
  }
  var lost = 0
  let quick = CaneyQuickWindow(lost: { lost += 1 })
  let size = NSSize(width: 360, height: 80)
  let windows = [plainWindow(), plainWindow()]
  for it in windows {
    quick.prepare(it)
    // As Flutter does at a window's first frame.
    it.orderFront(nil)
    turn(0.5)
  }
  let (first, second) = (windows[0], windows[1])

  finder.activate(options: [])
  let behind = turn(5) { !app.isActive }
  var had: Bool?
  quick.open(first, size: size) { had = $0 }
  turn(2) { had != nil }
  check("a quick window opened from behind Finder has the keyboard", behind && had == true, "behind: \(behind), had: \(String(describing: had))")

  var next: Bool?
  quick.close(first, giveBack: true) { quick.open(second, size: size) { next = $0 } }
  turn(3)
  check(
    "one opened from it has the keyboard, and keeps it", next == true && second.isKeyWindow && lost == 0,
    "had: \(String(describing: next)), key: \(second.isKeyWindow), lost: \(lost)")
  quick.close(second, giveBack: true) {}
  turn(3) { !app.isActive }
  let front = NSWorkspace.shared.frontmostApplication
  check(
    "... and closed, Finder is in front again", !app.isActive && front?.bundleIdentifier == "com.apple.finder",
    "the app active: \(app.isActive), in front: \(front?.bundleIdentifier ?? "nothing")")
  windows.forEach { $0.close() }
}

func checkOrders() {
  checkMainWindow()
  checkTray()
  checkQuickWindow()
}
