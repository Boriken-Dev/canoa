import AppKit
import UserNotifications

// Checks caney's notices (macos/caney/Sources/caney/CaneyNotices.swift) over a stand-in centre (CentreStandIn.swift), with no
// Flutter: what is sent to Dart is recorded with the thread it was sent on. The real centre is only asked whether this process
// can have one: it has no bundle, so it cannot, and asking must not end it.

/// Runs the main run loop until [done] says so, for at most [seconds]; whether it did.
@discardableResult
func spin(until done: () -> Bool, seconds: Double = 5) -> Bool {
  let end = Date().addingTimeInterval(seconds)
  while !done() {
    if Date() > end { return false }
    RunLoop.main.run(until: Date().addingTimeInterval(0.01))
  }
  return true
}

/// What [start] gives its completion, and whether it gave it on the main thread.
func answer<T>(_ start: (@escaping (T) -> Void) -> Void) -> (value: T?, onMain: Bool) {
  var value: T?
  var onMain = false
  start {
    value = $0
    onMain = Thread.isMainThread
  }
  spin(until: { value != nil })
  return (value, onMain)
}

struct Failure: LocalizedError {
  let errorDescription: String?
}

func noticeChecks() {
  let system = CaneyNotices.systemCentre()
  check(
    "a process with no bundle identifier has no centre, says why, and lives",
    system.centre == nil && system.reason?.contains("bundle") == true, "\(String(describing: system.reason))")
  CaneyNotices.makeCentre = CaneyNotices.systemCentre
  let bare = CaneyNotices(send: { _, _ in })
  let bareSettings = answer { bare.settings($0) }.value
  check(
    "there, the settings answer unavailable with the reason",
    (bareSettings?["unavailable"] as? String)?.contains("bundle") == true, "\(String(describing: bareSettings))")
  let bareShow = answer { done in bare.show(id: "a", title: "A", body: nil, silent: false) { done($0 ?? "") } }.value
  check("and a show answers the reason", bareShow?.contains("bundle") == true, "\(String(describing: bareShow))")

  let centre = CentreStandIn()
  let apps = AppsOwnDelegate()
  centre.delegate = apps
  var made = 0
  CaneyNotices.makeCentre = {
    made += 1
    return (centre, nil)
  }
  var sent: [(method: String, arguments: [String: Any], onMain: Bool)] = []
  let notices = CaneyNotices(send: { sent.append(($0, $1, Thread.isMainThread)) })
  NotificationCenter.default.post(name: NSApplication.didBecomeActiveNotification, object: NSApp)
  spin(until: { false }, seconds: 0.2)
  check(
    "making it, and the app becoming active, touch no centre",
    made == 0 && centre.callsNow().isEmpty && sent.isEmpty, "\(made) \(centre.callsNow())")

  centre.status = 2
  centre.alerts = 1
  centre.style = 0
  var settings = answer { notices.settings($0) }
  check(
    "the settings are the centre's raw values, answered on the main thread",
    settings.value?["status"] as? Int == 2 && settings.value?["alerts"] as? Int == 1
      && settings.value?["style"] as? Int == 0 && settings.onMain, "\(String(describing: settings.value))")
  check("the centre is made once, at the first use", made == 1)
  check("reading the settings sets no delegate", centre.delegate === apps)

  centre.reset()
  for status in [1, 2, 3] {
    centre.status = status
    settings = answer { notices.ask($0) }
    check(
      "ask puts no question when the status is \(status)",
      !centre.callsNow().contains("request") && settings.value?["status"] as? Int == status,
      "\(centre.callsNow())")
  }
  centre.reset()
  centre.status = 0
  settings = answer { notices.ask($0) }
  check(
    "ask puts the question when not determined, then reads again",
    centre.callsNow() == ["settings", "request", "settings"] && settings.value?["status"] as? Int == 2
      && settings.onMain, "\(centre.callsNow()) \(String(describing: settings.value))")
  centre.status = 0
  centre.askFails = Failure(errorDescription: "Notifications are not allowed for this application")
  settings = answer { notices.ask($0) }
  check(
    "a question macOS would not put answers its error",
    (settings.value?["failed"] as? String)?.contains("not allowed") == true, "\(String(describing: settings.value))")
  centre.refuses = true
  settings = answer { notices.ask($0) }
  check(
    "a refusal that comes with an error is the refusal, not a centre that cannot ask",
    settings.value?["status"] as? Int == 1 && settings.value?["failed"] == nil, "\(String(describing: settings.value))")
  centre.refuses = false
  centre.status = 0
  centre.askFails = nil
  centre.status = 2

  centre.reset()
  let prefix = CaneyNotices.prefix
  var shown = answer { done in notices.show(id: "a", title: "Title", body: "Body", silent: false) { done($0 ?? "") } }
  let request = centre.requests[prefix + "a"]
  check(
    "show adds a request of caney's identifier with the words and a sound",
    shown.value == "" && shown.onMain && request?.content.title == "Title" && request?.content.body == "Body"
      && request?.content.sound != nil && request?.trigger == nil, "\(String(describing: shown.value))")
  check("the prefix is caney's own", prefix.hasPrefix("caney") && prefix.hasSuffix(":"))
  check("the first show makes caney the delegate", centre.delegate === notices)
  _ = answer { done in notices.show(id: "s", title: "Quiet", body: nil, silent: true) { done($0 ?? "") } }
  check(
    "a silent notice has no sound, and no body when none is given",
    centre.requests[prefix + "s"]?.content.sound == nil && centre.requests[prefix + "s"]?.content.body == "")
  _ = answer { done in notices.show(id: "a", title: "Again", body: nil, silent: false) { done($0 ?? "") } }
  check(
    "the same id is the same identifier, so it replaces",
    centre.requests[prefix + "a"]?.content.title == "Again" && centre.callsNow().filter { $0 == "add:\(prefix)a" }.count == 2)
  centre.addFails = Failure(errorDescription: "too many")
  shown = answer { done in notices.show(id: "b", title: "B", body: nil, silent: false) { done($0 ?? "") } }
  check("a show the centre refuses answers its error", shown.value == "too many", "\(String(describing: shown.value))")
  centre.addFails = nil

  centre.reset()
  notices.remove(id: "s")
  check(
    "remove takes the identifier away, pending and delivered",
    centre.callsNow() == ["remove:\(prefix)s"] && centre.requests[prefix + "s"] == nil, "\(centre.callsNow())")

  // The delegate, called from the centre's thread.
  var options: UInt?
  centre.present(centre.requests[prefix + "a"]!) { options = $0 }
  spin(until: { options != nil })
  let all = UNNotificationPresentationOptions([.banner, .list, .sound]).rawValue
  check("a notice of caney's is presented while the app is active, with its sound", options == all, "\(String(describing: options))")
  options = nil
  centre.present(CentreStandIn.request("app.own")) { options = $0 }
  spin(until: { options != nil })
  check(
    "another notice is passed to the delegate that was there, and its answer kept",
    options == UNNotificationPresentationOptions.list.rawValue && apps.heard == ["present:app.own"],
    "\(String(describing: options)) \(apps.heard)")

  sent = []
  var completed = 0
  centre.respond(prefix + "a") { completed += 1 }
  spin(until: { completed == 1 && !sent.isEmpty })
  spin(until: { false }, seconds: 0.2)
  check(
    "a click on caney's notice is sent once, on the main thread, with the id",
    sent.count == 1 && sent[0].method == "clicked" && sent[0].arguments["id"] as? String == "a" && sent[0].onMain,
    "\(sent)")
  sent = []
  centre.respond(prefix + "a", action: UNNotificationDismissActionIdentifier) { completed += 1 }
  spin(until: { completed == 2 })
  spin(until: { false }, seconds: 0.2)
  check("a dismissal is not a click", sent.isEmpty, "\(sent)")
  centre.respond("app.own") { completed += 1 }
  spin(until: { completed == 3 })
  spin(until: { false }, seconds: 0.2)
  check(
    "a click on another notice goes to the delegate that was there, and nothing is sent",
    sent.isEmpty && apps.heard.last == "receive:app.own", "\(sent) \(apps.heard)")

  sent = []
  centre.status = 1
  NotificationCenter.default.post(name: NSApplication.didBecomeActiveNotification, object: NSApp)
  spin(until: { !sent.isEmpty })
  check(
    "as the app becomes active the settings are read again and sent, on the main thread",
    sent.count == 1 && sent[0].method == "settings" && sent[0].arguments["status"] as? Int == 1 && sent[0].onMain,
    "\(sent)")
  centre.status = 2

  centre.reset()
  let other = UNNotificationRequest(identifier: "app.kept", content: UNMutableNotificationContent(), trigger: nil)
  _ = answer { done in centre.add(other) { done($0 == nil) } }
  var forgotten = false
  notices.forget { forgotten = true }
  spin(until: { forgotten })
  check(
    "forget takes away every notice of caney's, and leaves the app's other ones",
    forgotten && centre.requests.keys.allSatisfy { !$0.hasPrefix(prefix) } && centre.requests["app.kept"] != nil,
    "\(centre.requests.keys.sorted())")

  // Another delegate with no previous one: a notice not caney's is not presented.
  let lone = CentreStandIn()
  CaneyNotices.makeCentre = { (lone, nil) }
  let loneNotices = CaneyNotices(send: { _, _ in })
  lone.status = 2
  _ = answer { done in loneNotices.show(id: "x", title: "X", body: nil, silent: false) { done($0 ?? "") } }
  options = nil
  lone.present(CentreStandIn.request("app.own")) { options = $0 }
  spin(until: { options != nil })
  check("with no delegate before caney's, another notice is not presented", options == 0, "\(String(describing: options))")
  var loneDone = false
  lone.respond("app.own") { loneDone = true }
  check("and its click is answered", spin(until: { loneDone }))

  // Bringing a window forward: miniaturized, then behind another.
  let window = NSWindow(
    contentRect: NSRect(x: 240, y: 240, width: 300, height: 200), styleMask: [.titled, .miniaturizable], backing: .buffered,
    defer: false)
  window.isReleasedWhenClosed = false
  let front = NSWindow(
    contentRect: NSRect(x: 260, y: 260, width: 300, height: 200), styleMask: [.titled], backing: .buffered, defer: false)
  front.isReleasedWhenClosed = false
  window.makeKeyAndOrderFront(nil)
  front.makeKeyAndOrderFront(nil)
  window.miniaturize(nil)
  let miniaturized = spin(until: { window.isMiniaturized })
  CaneyNotices.bringForward(window)
  let restored = spin(until: { !window.isMiniaturized && window.isVisible })
  check("a miniaturized window is brought back", miniaturized && restored, "\(miniaturized) \(restored)")
  front.makeKeyAndOrderFront(nil)
  CaneyNotices.bringForward(window)
  spin(until: { window.isKeyWindow })
  let ordered = NSApp.orderedWindows.firstIndex(of: window).map { index in
    NSApp.orderedWindows.firstIndex(of: front).map { index < $0 } ?? true
  } ?? false
  check("a window behind another is put in front of it", ordered)
  print("NOTE after bringing it forward the window is key: \(window.isKeyWindow), main: \(window.isMainWindow), the app active: \(NSApp.isActive)")
  window.close()
  front.close()

  // Once the app terminates nothing is sent.
  sent = []
  NotificationCenter.default.post(name: NSApplication.willTerminateNotification, object: NSApp)
  _ = answer { done in notices.show(id: "late", title: "Late", body: nil, silent: false) { done($0 ?? "") } }
  completed = 0
  centre.respond(prefix + "late") { completed += 1 }
  spin(until: { completed == 1 })
  centre.status = 1
  NotificationCenter.default.post(name: NSApplication.didBecomeActiveNotification, object: NSApp)
  spin(until: { false }, seconds: 0.3)
  check("after the app terminates no click or setting is sent", sent.isEmpty, "\(sent)")
}
