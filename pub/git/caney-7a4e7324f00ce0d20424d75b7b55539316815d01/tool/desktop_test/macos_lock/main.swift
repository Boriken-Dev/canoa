import AppKit

// What macOS does with a mouse parted from its pointer (CGAssociateMouseAndMouseCursorPosition), for a lock of the pointer. In plain
// AppKit: no Flutter, and no permission asked for. `check_macos.sh --only lock` builds and runs it.
//
//   lock [--no-motion | --rehearse]
//
// Two programs, this one twice. The judge starts the holder, tells it what to do, says what motion it waits for (the lines beginning
// with WAIT) and reads the pointer's place from outside. The holder has a window in front, parts the mouse and tells every event of
// it as a local monitor gives them. The judge gives the mouse back after every step, and as it ends: nothing is held for more than two minutes.
//
// PASS and FAIL judge what a lock needs; FACT says what macOS did where either answer is one. The motion may come from anybody's
// hand or from whatever moves the mouse of a virtual machine. `--no-motion` runs only what needs none. `--rehearse` tries the
// judging itself: the motions are events the programs post to their own queues, so its FACT lines say nothing about macOS.

setvbuf(stdout, nil, _IOLBF, 0)
let arguments = Array(CommandLine.arguments.dropFirst())
let rehearsing = arguments.contains("--rehearse")

func uptime() -> Double { ProcessInfo.processInfo.systemUptime }
func place() -> CGPoint { CGEvent(source: nil)?.location ?? .zero }
// CoreGraphics still answers it, but its headers give it to no new program.
let cursorIsVisible = unsafeBitCast(
  dlsym(UnsafeMutableRawPointer(bitPattern: -2), "CGCursorIsVisible")!, to: (@convention(c) () -> UInt32).self)
func shown() -> Bool { cursorIsVisible() != 0 }
func onMain(_ work: @escaping () -> Void) { DispatchQueue.main.async(execute: work) }

/// The monitor's words for the mouse's events, one a line.
func words(_ event: NSEvent) -> String {
  switch event.type {
  case .leftMouseDown, .rightMouseDown, .otherMouseDown: return "down \(event.buttonNumber)"
  case .leftMouseUp, .rightMouseUp, .otherMouseUp: return "up \(event.buttonNumber)"
  case .scrollWheel: return "wheel \(event.scrollingDeltaX) \(event.scrollingDeltaY)"
  default:
    let first = CGGetLastMouseDelta()
    let again = CGGetLastMouseDelta()
    let dragged = event.type != .mouseMoved
    return "motion \(event.timestamp) \(event.deltaX) \(event.deltaY) \(dragged ? 1 : 0) \(first.0) \(first.1) \(again.0) \(again.1)"
  }
}

let mouseEvents: NSEvent.EventTypeMask = [
  .mouseMoved, .leftMouseDragged, .rightMouseDragged, .otherMouseDragged, .leftMouseDown, .leftMouseUp, .rightMouseDown,
  .rightMouseUp, .otherMouseDown, .otherMouseUp, .scrollWheel,
]

func makeWindow(_ title: String) -> NSWindow {
  let screen = NSScreen.main!.frame
  let window = NSWindow(
    contentRect: NSRect(x: screen.midX - 350, y: screen.midY - 250, width: 700, height: 500), styleMask: [.titled],
    backing: .buffered, defer: false)
  window.title = title
  window.acceptsMouseMovedEvents = true
  return window
}

/// A rehearsal's hand: moves the pointer unless the mouse is parted, and posts the event a mouse would have made to this program.
final class Hand {
  var parted = false

  private func post(_ event: CGEvent?) {
    guard let event = event else { return }
    event.timestamp = mach_absolute_time()
    if let made = NSEvent(cgEvent: event) { NSApplication.shared.postEvent(made, atStart: false) }
  }

  func move(_ x: Double, _ y: Double, times: Int, button: Bool = false) {
    for _ in 0..<times {
      if !parted { CGWarpMouseCursorPosition(CGPoint(x: place().x + x, y: place().y + y)) }
      let event = CGEvent(
        mouseEventSource: nil, mouseType: button ? .leftMouseDragged : .mouseMoved, mouseCursorPosition: place(),
        mouseButton: .left)
      event?.setDoubleValueField(.mouseEventDeltaX, value: x)
      event?.setDoubleValueField(.mouseEventDeltaY, value: y)
      post(event)
      usleep(10000)
    }
  }

  func click() {
    for type in [CGEventType.leftMouseDown, .leftMouseUp] {
      post(CGEvent(mouseEventSource: nil, mouseType: type, mouseCursorPosition: place(), mouseButton: .left))
    }
  }

  func wheel() {
    post(CGEvent(scrollWheelEvent2Source: nil, units: .line, wheelCount: 1, wheel1: -1, wheel2: 0, wheel3: 0))
  }
}

// MARK: - The holder

/// The lock as an app would have it: the pointer hidden, the mouse parted, and a watcher that ends both when the main thread stays still.
final class Lock {
  private let guarding = NSLock()
  private var held = false
  private var beat = uptime()
  private var beating: Timer?
  private var watcher: DispatchSourceTimer?

  func take(watched: Bool) -> Int32 {
    let answer = CGAssociateMouseAndMouseCursorPosition(0).rawValue
    CGDisplayHideCursor(CGMainDisplayID())
    held = true
    guard watched else { return answer }
    beat = uptime()
    beating = Timer.scheduledTimer(withTimeInterval: 0.25, repeats: true) { [self] _ in
      guarding.lock()
      beat = uptime()
      guarding.unlock()
    }
    let timer = DispatchSource.makeTimerSource(queue: .global())
    timer.schedule(deadline: .now() + 0.5, repeating: 0.5)
    timer.setEventHandler { [self] in
      guarding.lock()
      let still = uptime() - beat
      guarding.unlock()
      if still > 3 { print("watcher \(free())") }
    }
    timer.resume()
    watcher = timer
    return answer
  }

  /// From any thread; what the system answered, or -1 when nothing was held.
  @discardableResult
  func free() -> Int32 {
    guarding.lock()
    defer { guarding.unlock() }
    guard held else { return -1 }
    held = false
    hand.parted = false
    CGDisplayShowCursor(CGMainDisplayID())
    return CGAssociateMouseAndMouseCursorPosition(1).rawValue
  }

  func release() -> Int32 {
    beating?.invalidate()
    watcher?.cancel()
    watcher = nil
    return free()
  }
}

let hand = Hand()
var kept: [Any] = []

func runHolder() -> Never {
  let app = NSApplication.shared
  app.setActivationPolicy(.regular)
  let window = makeWindow("The pointer's lock: move the mouse when asked")
  let lock = Lock()
  if let monitor = NSEvent.addLocalMonitorForEvents(
    matching: mouseEvents,
    handler: {
      print(words($0))
      return $0
    })
  {
    kept.append(monitor)
  }
  for (name, word) in [
    (NSApplication.didBecomeActiveNotification, "front 1"), (NSApplication.didResignActiveNotification, "front 0"),
  ] {
    kept.append(NotificationCenter.default.addObserver(forName: name, object: nil, queue: nil) { _ in print(word) })
  }
  let rehearsed = DispatchQueue(label: "hand")
  Thread.detachNewThread {
    while let line = readLine() {
      let word = line.split(separator: " ").map(String.init)
      switch word[0] {
      case "take", "watch":
        onMain {
          hand.parted = true
          print("took \(lock.take(watched: word[0] == "watch")) visible \(shown() ? 1 : 0)")
        }
      case "release": onMain { print("released \(lock.release()) visible \(shown() ? 1 : 0)") }
      case "hang":
        onMain {
          Thread.sleep(forTimeInterval: Double(word[1])!)
          print("hung")
        }
      case "front": onMain { app.activate(ignoringOtherApps: true) }
      case "move", "drag":
        rehearsed.async { hand.move(Double(word[1])!, Double(word[2])!, times: Int(word[3])!, button: word[0] == "drag") }
      case "click": rehearsed.async { hand.click() }
      case "wheel": rehearsed.async { hand.wheel() }
      default: print("unknown \(line)")
      }
    }
    // The judge is gone: nothing may stay held.
    lock.free()
    exit(0)
  }
  window.makeKeyAndOrderFront(nil)
  app.activate(ignoringOtherApps: true)
  print("ready \(CGPreflightPostEventAccess() ? 1 : 0)")
  app.run()
  exit(0)
}

// MARK: - The judge

struct Motion {
  let time: Double
  let x: Double
  let y: Double
  let dragged: Bool
  let last: [Double]
}

/// The holder's process and what it said.
final class Holder {
  let process = Process()
  private let input = Pipe()
  private let output = Pipe()
  private let guarding = NSLock()
  private var told: [String] = []
  private var rest = Data()

  init() {
    process.executableURL = URL(fileURLWithPath: CommandLine.arguments[0])
    process.arguments = ["--holder"] + (rehearsing ? ["--rehearse"] : [])
    process.standardInput = input
    process.standardOutput = output
    output.fileHandleForReading.readabilityHandler = { [self] handle in
      guarding.lock()
      defer { guarding.unlock() }
      rest.append(handle.availableData)
      while let end = rest.firstIndex(of: 10) {
        told.append(String(decoding: rest[rest.startIndex..<end], as: UTF8.self))
        rest.removeSubrange(rest.startIndex...end)
      }
    }
    try! process.run()
  }

  func say(_ line: String) { input.fileHandleForWriting.write((line + "\n").data(using: .utf8)!) }

  var lines: [String] {
    guarding.lock()
    defer { guarding.unlock() }
    return told
  }

  /// The first line after the first [skipped] that begins with [start], waited for.
  func hear(_ start: String, after skipped: Int, seconds: Double = 10) -> String? {
    let end = uptime() + seconds
    while uptime() < end {
      if let line = lines.dropFirst(skipped).first(where: { $0.hasPrefix(start) }) { return line }
      usleep(20000)
    }
    return nil
  }

  func motions(after skipped: Int) -> [Motion] { motionsIn(Array(lines.dropFirst(skipped))) }

  func end() {
    output.fileHandleForReading.readabilityHandler = nil
    if process.isRunning { kill(process.processIdentifier, SIGKILL) }
    process.waitUntilExit()
  }
}

func motionsIn(_ lines: [String]) -> [Motion] {
  lines.compactMap { line in
    let word = line.split(separator: " ")
    guard word.first == "motion", word.count == 9 else { return nil }
    let number = word.dropFirst().map { Double($0) ?? 0 }
    return Motion(time: number[0], x: number[1], y: number[2], dragged: number[3] == 1, last: Array(number[4...7]))
  }
}

/// Where the pointer is, read all the time on a thread of its own.
final class Track {
  private let guarding = NSLock()
  private var places: [(time: Double, at: CGPoint)] = []

  func start() {
    Thread.detachNewThread { [self] in
      while true {
        let at = place()
        guarding.lock()
        places.append((uptime(), at))
        guarding.unlock()
        usleep(5000)
      }
    }
  }

  /// The widest the pointer was from where it was at [begin], until [end].
  func moved(_ begin: Double, _ end: Double) -> Double {
    guarding.lock()
    defer { guarding.unlock() }
    let seen = places.filter { $0.time >= begin && $0.time <= end }
    guard let from = seen.first?.at else { return 0 }
    return seen.map { hypot($0.at.x - from.x, $0.at.y - from.y) }.max() ?? 0
  }
}

var passed = 0
var failed = 0
func judge(_ name: String, _ good: Bool, _ seen: String = "") {
  if good { passed += 1 } else { failed += 1 }
  print("\(good ? "PASS" : "FAIL") \(name)\(seen.isEmpty ? "" : ": \(seen)")")
}
func fact(_ line: String) { print("FACT \(rehearsing ? "(rehearsed) " : "")\(line)") }
func text(_ value: Double) -> String { String(format: "%.1f", value) }

let track = Track()
var ownLines: [String] = []
let ownGuard = NSLock()
var asked = 0

/// Says what to do, and in a rehearsal does it with [rehearsal].
func ask(_ what: String, _ rehearsal: @escaping () -> Void) {
  asked += 1
  print("WAIT \(asked) \(what)")
  if rehearsing { Thread.detachNewThread(rehearsal) }
}

/// Waits for [enough], then until nothing new came for a second.
func settle(_ count: () -> Int, until enough: () -> Bool) -> Bool {
  let end = uptime() + 30
  while !enough() {
    if uptime() > end { return false }
    usleep(50000)
  }
  var before = -1
  while count() != before && uptime() < end {
    before = count()
    usleep(1_000_000)
  }
  return true
}

func toMiddle() {
  let screen = CGDisplayBounds(CGMainDisplayID())
  CGWarpMouseCursorPosition(CGPoint(x: screen.midX, y: screen.midY))
  usleep(300000)
}

func giveBack() {
  CGAssociateMouseAndMouseCursorPosition(1)
}

func sum(_ motions: [Motion]) -> (x: Double, y: Double) {
  motions.reduce((0, 0)) { ($0.0 + $1.x, $0.1 + $1.y) }
}

func startHolder() -> Holder? {
  let holder = Holder()
  guard let ready = holder.hear("ready", after: 0), holder.hear("front 1", after: 0) != nil else {
    judge("the holder's window came to the front", false, holder.lines.joined(separator: "; "))
    holder.end()
    return nil
  }
  if asked == 0 && passed == 0 { fact("the permission to post events is \(ready == "ready 1" ? "" : "not ")there") }
  return holder
}

func take(_ holder: Holder, watched: Bool = false) -> Bool {
  let mark = holder.lines.count
  holder.say(watched ? "watch" : "take")
  let answer = holder.hear("took", after: mark)
  return answer == "took 0 visible 0"
}

// What needs no motion: whether the calls answer, and what becomes of the hidden pointer.
func withoutMotion() {
  guard let holder = startHolder() else { return }
  toMiddle()
  let before = place()
  judge("parting the mouse and hiding the pointer are answered without a permission", take(holder))
  fact("another program sees the pointer as \(shown() ? "shown" : "hidden") meanwhile")
  judge("the pointer stays as the mouse is parted", place() == before, "\(before) before, \(place()) after")
  let there = CGPoint(x: before.x + 40, y: before.y + 30)
  CGWarpMouseCursorPosition(there)
  usleep(200000)
  fact("another program \(place() == there ? "could" : "could not") put the pointer somewhere else meanwhile")
  var mark = holder.lines.count
  holder.say("release")
  let released = holder.hear("released", after: mark)
  judge("joining them again and showing the pointer are answered", released == "released 0 visible 1", released ?? "nothing")

  mark = holder.lines.count
  judge("held again, with a watcher", take(holder, watched: true))
  holder.say("hang 7")
  let begin = uptime()
  let freed = holder.hear("watcher", after: mark, seconds: 6)
  judge("the watcher's call is answered while the main thread is still", freed == "watcher 0", "\(freed ?? "nothing") after \(text(uptime() - begin)) s")
  fact("another program sees the pointer as \(shown() ? "shown" : "hidden") after the watcher")
  _ = holder.hear("hung", after: mark)
  holder.end()
  giveBack()

  for killed in [false, true] {
    guard let holder = startHolder() else { return }
    judge("held once more, without a watcher", take(holder))
    if killed { kill(holder.process.processIdentifier, SIGKILL) } else { holder.say("hang 8") }
    usleep(4_000_000)
    let name = killed ? "killed" : "hung"
    fact("the pointer that a holder hid is \(shown() ? "shown" : "hidden") 4 seconds after it \(killed ? "was killed" : "hung")")
    if !killed {
      onMain { NSApplication.shared.activate(ignoringOtherApps: true) }
      usleep(1_500_000)
      let front = DispatchQueue.main.sync { NSApplication.shared.isActive }
      fact("another program \(front ? "came" : "did not come") to the front of the \(name) one; the pointer is \(shown() ? "shown" : "hidden") then")
    }
    holder.end()
    giveBack()
  }
}

func withMotion() {
  guard let holder = startHolder() else { return }
  toMiddle()

  // The mouse as ever: what the events say against where the pointer went.
  var mark = holder.lines.count
  let from = place()
  ask("Move the mouse to the right, about 300 pixels, and stop. The pointer must not reach an edge (30 s)") { holder.say("move 10 0 30") }
  let came = settle({ holder.motions(after: mark).count }, until: { sum(holder.motions(after: mark)).x > 100 })
  var motions = holder.motions(after: mark)
  var total = sum(motions)
  let went = place()
  judge(
    "not parted: the motions add up to where the pointer went", came && abs(total.x - (went.x - from.x)) <= 3 && abs(total.y - (went.y - from.y)) <= 3,
    "\(motions.count) events, \(text(total.x)) \(text(total.y)) told, \(text(went.x - from.x)) \(text(went.y - from.y)) gone")

  // Locked.
  toMiddle()
  judge("the lock is taken", take(holder))
  mark = holder.lines.count
  let begin = uptime()
  ask("Move the mouse to the right, about 300 pixels, and stop. The pointer is hidden and must stay (30 s)") { holder.say("move 10 0 30") }
  let right = settle({ holder.motions(after: mark).count }, until: { sum(holder.motions(after: mark)).x > 100 })
  motions = holder.motions(after: mark)
  total = sum(motions)
  judge("parted: a motion to the right is told", right && abs(total.y) < total.x, "\(motions.count) events, \(text(total.x)) \(text(total.y))")
  let times = motions.map(\.time)
  judge("parted: no event is told twice", !motions.isEmpty && Set(times).count == times.count, "\(times.count) events")
  let same = motions.filter { $0.last[0] == $0.last[2] && $0.last[1] == $0.last[3] }.count
  let own = motions.filter { $0.last[0] == $0.x && $0.last[1] == $0.y }.count
  fact("CGGetLastMouseDelta read twice at an event gave the same again \(same) of \(motions.count) times, and the event's own motion \(own) times")
  let downMark = holder.lines.count
  ask("Move the mouse down, about 200 pixels, and stop (30 s)") { holder.say("move 0 10 20") }
  let down = settle({ holder.motions(after: downMark).count }, until: { sum(holder.motions(after: downMark)).y > 100 })
  total = sum(holder.motions(after: downMark))
  judge("parted: a motion down is told, y downwards", down && abs(total.x) < total.y, "\(text(total.x)) \(text(total.y))")
  mark = holder.lines.count
  ask("Press the left button, move to the right with it held, let go; then turn the wheel (30 s)") {
    holder.say("click")
    holder.say("drag 10 0 5")
    holder.say("wheel")
  }
  _ = settle({ holder.lines.count }, until: {
    let new = holder.lines.dropFirst(mark)
    return new.contains("up 0") && new.contains { $0.hasPrefix("wheel") }
  })
  let new = Array(holder.lines.dropFirst(mark))
  judge("parted: the button comes", new.contains("down 0") && new.contains("up 0"))
  judge("parted: the motion with the button held comes", motionsIn(new).contains { $0.dragged && $0.x > 0 })
  judge("parted: the wheel comes", new.contains { $0.hasPrefix("wheel") })
  judge("parted: the pointer stayed all the while", track.moved(begin, uptime()) < 1, "\(text(track.moved(begin, uptime()))) pixels")
  mark = holder.lines.count
  holder.say("release")
  _ = holder.hear("released", after: mark)
  hand.parted = false
  let after = uptime()
  ask("Move the mouse to the right, about 300 pixels: the pointer goes again (30 s)") { holder.say("move 10 0 30") }
  judge("released: the pointer goes again", settle({ 0 }, until: { track.moved(after, uptime()) > 50 }))
  holder.end()

  for watched in [false, true] {
    let name = watched ? "hung, with the watcher" : "hung"
    guard let holder = moving(watched: watched, name) else { continue }
    let mark = holder.lines.count
    holder.say("hang 8")
    _ = holder.hear("hung", after: mark, seconds: 12)
    let end = uptime()
    usleep(1_500_000)
    // Motion during the hang is seen by its times, by the pointer, or by going on after it.
    let motions = holder.motions(after: mark)
    let gone = track.moved(end - 4, end)
    let sure = gone > 20 || motions.contains { $0.time > end - 4 }
    if !sure {
      judge("\(name): the mouse was moved meanwhile", false, "nothing of it was seen")
    } else if watched {
      judge("\(name): the pointer goes again", gone > 20, "\(text(gone)) pixels in the last 4 of 8 seconds")
    } else {
      fact("\(name): the pointer \(gone > 20 ? "goes again" : "stays") by itself, \(text(gone)) pixels in the last 4 of 8 seconds")
    }
    done(holder)
  }

  if let holder = moving(watched: false, "not in front") {
    ownFront()
    let begin = uptime()
    if rehearsing { hand.move(6, 0, times: 100) }
    while uptime() < begin + 4 { usleep(50000) }
    report("not in front", begin)
    done(holder)
  }
  if let holder = moving(watched: false, "killed") {
    kill(holder.process.processIdentifier, SIGKILL)
    holder.process.waitUntilExit()
    ownFront()
    let begin = uptime()
    if rehearsing { hand.move(6, 0, times: 100) }
    while uptime() < begin + 4 { usleep(50000) }
    report("killed", begin)
    done(holder)
  }
}

/// A holder with the lock, the mouse being moved all the time.
func moving(watched: Bool, _ name: String) -> Holder? {
  guard let holder = startHolder() else { return nil }
  toMiddle()
  guard take(holder, watched: watched) else {
    judge("\(name): the lock is taken", false)
    done(holder)
    return nil
  }
  let mark = holder.lines.count
  ask("Move the mouse to and fro and go on until STOP (30 s to begin)") {
    for _ in 0..<12 {
      holder.say("move 6 0 50")
      holder.say("move -6 0 50")
    }
  }
  let end = uptime() + 30
  while holder.motions(after: mark).count < 10 {
    if uptime() > end || !holder.process.isRunning {
      judge("\(name): the mouse is moved", false, "\(holder.motions(after: mark).count) events in 30 s")
      done(holder)
      return nil
    }
    usleep(20000)
  }
  return holder
}

func ownFront() {
  onMain { NSApplication.shared.activate(ignoringOtherApps: true) }
  usleep(1_000_000)
  if !DispatchQueue.main.sync(execute: { NSApplication.shared.isActive }) { judge("the other program came to the front", false) }
}

/// What the pointer did from [begin] on, with this program in front.
func report(_ name: String, _ begin: Double) {
  ownGuard.lock()
  let motions = motionsIn(ownLines).filter { $0.time > begin }.count
  ownGuard.unlock()
  let gone = track.moved(begin, uptime())
  if gone <= 20 && motions == 0 { return judge("\(name): the mouse was moved meanwhile", false, "nothing of it was seen") }
  fact("\(name): the pointer \(gone > 20 ? "goes again" : "stays") by itself, \(text(gone)) pixels and \(motions) events of another program's in 4 seconds")
}

func done(_ holder: Holder) {
  holder.end()
  giveBack()
  print("STOP")
  usleep(1_500_000)
}

func runJudge() -> Never {
  let app = NSApplication.shared
  app.setActivationPolicy(.regular)
  let window = makeWindow("Another program")
  if let monitor = NSEvent.addLocalMonitorForEvents(
    matching: mouseEvents,
    handler: {
      ownGuard.lock()
      ownLines.append(words($0))
      ownGuard.unlock()
      return $0
    })
  {
    kept.append(monitor)
  }
  window.orderBack(nil)
  Thread.detachNewThread {
    let before = place()
    track.start()
    if !arguments.contains("--no-motion") { withMotion() } else { withoutMotion() }
    giveBack()
    CGWarpMouseCursorPosition(before)
    print("DONE \(passed) passed, \(failed) failed\(rehearsing ? ", a rehearsal" : "")")
    exit(failed == 0 ? 0 : 1)
  }
  app.run()
  exit(0)
}

if arguments.contains("--holder") { runHolder() } else { runJudge() }
