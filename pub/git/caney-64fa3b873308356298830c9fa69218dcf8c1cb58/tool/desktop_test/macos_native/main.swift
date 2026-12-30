// Checks caney's macOS drop view and pasteboard reader (macos/caney/Sources/caney/CaneyFiles.swift) in a real AppKit window, with
// no Flutter: the view is put over a plain view in an NSWindow, called as AppKit calls a drag destination with a stand-in
// NSDraggingInfo over a pasteboard of its own, and the pastes read pasteboards of their own. The general pasteboard is not touched.
// A C function in this file stands in for Dart. Then the clipboard of every kind (Clipboard.swift) and caney's notices over a stand-in
// centre (Notices.swift), and the rare orders of the main window, the icon in the menu bar and the quick window (Orders.swift).
//
//   xcrun swiftc -O -o caney_native_check macos/caney/Sources/caney/Caney{Files,Clipboard,Notices,MainWindow,Tray,QuickWindow}.swift \
//     tool/desktop_test/macos_native/{DraggingStandIn,Clipboard,CentreStandIn,Notices,Orders,main}.swift
//   ./caney_native_check      (in a logged-in session: it opens a window; prints PASS/FAIL lines, DONE, and exits 1 on a failure)
import AppKit

var passed = 0
var failed = 0

func check(_ name: String, _ ok: Bool, _ why: @autoclosure () -> String = "") {
  if ok {
    passed += 1
    print("PASS \(name)")
  } else {
    failed += 1
    print("FAIL \(name): \(why())")
  }
}

// What the stand-in for Dart heard, and what it answers: copy inside `takes` (physical pixels), none elsewhere.
struct Heard: Equatable {
  var key: Int64
  var kind: Int32
  var x: Int64
  var y: Int64
  var allowed: Int32
  var carries: Int32
  var paths: [String]
}

var heard: [Heard] = []
var takes = CGRect(x: 0, y: 0, width: 200, height: 100)
var insideDrop: (() -> Void)?

func pathsOf(_ bytes: UnsafePointer<UInt8>?, _ length: Int64) -> [String] {
  guard let bytes = bytes, length > 0 else { return [] }
  let data = Data(bytes: bytes, count: Int(length))
  return data.split(separator: 0, omittingEmptySubsequences: true).map {
    String(decoding: $0, as: UTF8.self)
  }
}

let dart: CaneyDragCall = { key, kind, x, y, allowed, carries, paths, length in
  heard.append(
    Heard(
      key: key, kind: kind, x: x, y: y, allowed: allowed, carries: carries,
      paths: pathsOf(paths, length)))
  if kind == 3 { insideDrop?() }
  guard kind <= 1 || kind == 3, allowed & 1 != 0 else { return 0 }
  if kind != 1 && carries != 1 { return 0 }
  return takes.contains(CGPoint(x: Double(x), y: Double(y))) ? 1 : 0
}

let otherDart: CaneyDragCall = { _, _, _, _, _, _, _, _ in
  heard.append(Heard(key: -1, kind: -1, x: 0, y: 0, allowed: 0, carries: 0, paths: []))
  return 0
}

let app = NSApplication.shared
app.setActivationPolicy(.accessory)

func makeWindow() -> (NSWindow, NSView) {
  let window = NSWindow(
    contentRect: NSRect(x: 200, y: 200, width: 400, height: 300),
    styleMask: [.titled, .closable], backing: .buffered, defer: false)
  window.isReleasedWhenClosed = false
  let host = NSView(frame: NSRect(x: 0, y: 0, width: 400, height: 300))
  host.autoresizingMask = [.width, .height]
  window.contentView = host
  // What Flutter's view is to the drop view: a view filling the host.
  let content = NSView(frame: host.bounds)
  content.autoresizingMask = [.width, .height]
  host.addSubview(content)
  window.orderFront(nil)
  return (window, host)
}

// In its real path (the temporary folder is under the link /var), as a file reference resolves to it.
let folder = URL(
  fileURLWithPath: String(cString: realpath(NSTemporaryDirectory(), nil)), isDirectory: true
).appendingPathComponent("caney-native-\(getpid())", isDirectory: true)
try! FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true)
let fileA = folder.appendingPathComponent("a.txt")
let fileB = folder.appendingPathComponent("Ñandú 日本 ✓.txt")
try! "a".write(to: fileA, atomically: true, encoding: .utf8)
try! "b".write(to: fileB, atomically: true, encoding: .utf8)

let pasteboards = (0..<6).map { NSPasteboard(name: NSPasteboard.Name("caney.check.\(getpid()).\($0)")) }

func put(_ pasteboard: NSPasteboard, _ write: (NSPasteboard) -> Void) -> NSPasteboard {
  pasteboard.clearContents()
  write(pasteboard)
  return pasteboard
}

// A drag's location in the window of a point of the host, the host's own coordinates having y upwards.
func windowPoint(_ host: NSView, x: CGFloat, yDown: CGFloat) -> NSPoint {
  host.convert(NSPoint(x: x, y: host.bounds.height - yDown), to: nil)
}

func run() {
  // Files, one by a file reference URL as Finder writes it.
  let files = put(pasteboards[0]) {
    $0.writeObjects([fileA as NSURL, ((fileB as NSURL).fileReferenceURL()! as NSURL)])
  }
  let promised = put(pasteboards[1]) {
    $0.declareTypes(
      [NSPasteboard.PasteboardType(NSFilePromiseReceiver.readableDraggedTypes.first!)], owner: nil)
    $0.setData(Data([1]), forType: NSPasteboard.PasteboardType(NSFilePromiseReceiver.readableDraggedTypes.first!))
  }
  let textOnly = put(pasteboards[2]) { $0.setString("words", forType: .string) }

  let (window, host) = makeWindow()
  let scale = window.backingScaleFactor
  print("NOTE the window's backing scale is \(scale)")

  CaneyDrops.start(dart)
  check("attach answers 0", CaneyDropView.attach(to: host, key: 11) == 0)
  let drop = host.subviews.last as? CaneyDropView
  check("the drop view is the topmost view of the host", drop != nil)
  guard let view = drop else { return }
  check("it covers the host", view.frame == host.bounds, "\(view.frame) \(host.bounds)")
  check("it takes no pointer", view.hitTest(NSPoint(x: 10, y: 10)) == nil)
  check(
    "it is registered for file URLs and promised files",
    view.registeredDraggedTypes.contains(.fileURL)
      && NSFilePromiseReceiver.readableDraggedTypes.allSatisfy {
        view.registeredDraggedTypes.contains(NSPasteboard.PasteboardType($0))
      })
  check("attaching again keeps one view", CaneyDropView.attach(to: host, key: 12) == 0
    && host.subviews.filter { $0 is CaneyDropView }.count == 1 && view.key == 12)
  window.setContentSize(NSSize(width: 500, height: 320))
  check("it follows the host's size", view.frame == host.bounds, "\(view.frame)")

  func info(_ x: CGFloat, _ y: CGFloat, _ pasteboard: NSPasteboard, _ operations: NSDragOperation = [.copy, .move, .link, .generic])
    -> DraggingStandIn
  {
    DraggingStandIn(
      window: window, location: windowPoint(host, x: x, yDown: y), operations: operations,
      pasteboard: pasteboard)
  }

  heard = []
  takes = CGRect(x: 0, y: 0, width: 200 * scale, height: 100 * scale)
  var operation = view.draggingEntered(info(50.5, 30, files))
  check("enter over the area that takes it answers copy", operation == .copy, "\(operation)")
  let expectedX = Int64((50.5 * scale).rounded())
  let expectedY = Int64((30 * scale).rounded())
  check(
    "enter tells Dart the key, the point in physical pixels from the top left, the effects and files",
    heard == [Heard(key: 12, kind: 0, x: expectedX, y: expectedY, allowed: 7, carries: 1, paths: [])],
    "\(heard)")
  heard = []
  operation = view.draggingUpdated(info(300, 200, files))
  check("over elsewhere answers none", operation == [] && heard.first?.kind == 1, "\(operation) \(heard)")
  operation = view.draggingUpdated(info(20, 20, files, [.move]))
  check(
    "a source that only moves is told as such, and gets none",
    operation == [] && heard.last?.allowed == 2, "\(heard)")
  view.draggingExited(info(0, 0, files))
  check("leaving is told", heard.last?.kind == 2)

  heard = []
  _ = view.draggingEntered(info(20, 20, files))
  check("prepare agrees", view.prepareForDragOperation(info(20, 20, files)))
  let dropped = view.performDragOperation(info(20, 20, files))
  check(
    "a drop gives each path, a file reference resolved, and is taken",
    dropped && heard.last?.kind == 3 && heard.last?.paths == [fileA.path, fileB.path],
    "\(dropped) \(heard.last.map { "\($0.paths)" } ?? "nothing")")
  heard = []
  check("a drop outside the area is not taken", !view.performDragOperation(info(300, 200, files)))

  heard = []
  operation = view.draggingEntered(info(20, 20, promised))
  check("files only promised are told as such, and get none", operation == [] && heard.last?.carries == 2, "\(heard)")
  operation = view.draggingEntered(info(20, 20, textOnly))
  check("text alone carries nothing, and gets none", operation == [] && heard.last?.carries == 0, "\(heard)")

  // The isolate ends (a hot restart): its finalizer stops its call with its token, and nothing is called until the next one
  // attaches the view again.
  heard = []
  caneyStop(UnsafeMutableRawPointer(bitPattern: Int(CaneyDrops.generation)))
  operation = view.draggingEntered(info(20, 20, files))
  check("after the isolate ended nothing is called, and the answer is none", operation == [] && heard.isEmpty)
  let ended = CaneyDrops.start(otherDart)
  operation = view.draggingEntered(info(20, 20, files))
  check("the next isolate is not called before it attaches the view", heard.isEmpty)
  CaneyDrops.start(dart)
  check("the next isolate attaches the same view", CaneyDropView.attach(to: host, key: 21) == 0)
  operation = view.draggingEntered(info(20, 20, files))
  check("and is called, with its key", operation == .copy && heard.last?.key == 21, "\(heard)")
  // A finalizer runs when the collector gets to it, which may be after the next isolate's start: it stops its own call alone.
  heard = []
  caneyStop(UnsafeMutableRawPointer(bitPattern: Int(ended)))
  operation = view.draggingEntered(info(20, 20, files))
  check(
    "an ended isolate's stop that comes after the next start leaves the next one called",
    operation == .copy && heard.last?.key == 21, "\(operation) \(heard)")

  // AppKit finds a drag's destination by its own search of the views registered for the drag's types, not by hitTest: the
  // window's frame view answers it through `_hitTest:dragTypes:`, private, asked here only.
  let search = NSSelectorFromString("_hitTest:dragTypes:")
  if let frameView = window.contentView?.superview,
    let method = class_getInstanceMethod(type(of: frameView), search)
  {
    typealias Search = @convention(c) (AnyObject, Selector, UnsafePointer<NSPoint>, NSSet) -> Unmanaged<NSView>?
    let ask = unsafeBitCast(method_getImplementation(method), to: Search.self)
    func found(_ types: [NSPasteboard.PasteboardType]) -> NSView? {
      var point = windowPoint(host, x: 20, yDown: 20)
      return ask(frameView, search, &point, NSSet(array: types.map(\.rawValue)))?.takeUnretainedValue()
    }
    let forFiles = found([.fileURL])
    check(
      "AppKit's search for a destination of file URLs answers the drop view, though its hitTest is nil",
      forFiles === view, "\(String(describing: forFiles))")
    check("and for text alone answers no view", found([.string]) == nil)
  } else {
    check("AppKit's search for a drag destination is there to ask", false, "no _hitTest:dragTypes: on the frame view")
  }

  // Another plug-in's view, registered for drags, is left alone; Flutter's text input view of no size is not one.
  let (otherWindow, otherHost) = makeWindow()
  let textInput = NSTextView(frame: .zero)
  otherHost.addSubview(textInput)
  check("an NSTextView of no size does not stop it", !CaneyDropView.registeredByAnother(otherHost))
  let theirs = NSView(frame: otherHost.bounds)
  theirs.registerForDraggedTypes([.fileURL])
  otherHost.addSubview(theirs)
  check("a host another plug-in registered is left alone", CaneyDropView.attach(to: otherHost, key: 30) == 1)
  check("and gets no drop view", !otherHost.subviews.contains { $0 is CaneyDropView })
  otherWindow.close()

  // Detaching tells nothing; closing the window tells once.
  heard = []
  CaneyDropView.detach(from: host)
  check("detach takes the view away and tells nothing", !host.subviews.contains { $0 is CaneyDropView } && heard.isEmpty)
  _ = CaneyDropView.attach(to: host, key: 40)
  let second = host.subviews.compactMap { $0 as? CaneyDropView }.first!
  heard = []
  window.close()
  check("closing the window tells closing once", heard.map(\.kind) == [4] && heard.first?.key == 40, "\(heard)")
  operation = second.draggingEntered(info(20, 20, files))
  check("nothing after", heard.count == 1 && operation == [])

  // An onFiles that closes the window and takes the view away inside the drop.
  let (third, thirdHost) = makeWindow()
  _ = CaneyDropView.attach(to: thirdHost, key: 50)
  var inside = thirdHost.subviews.compactMap { $0 as? CaneyDropView }.first
  insideDrop = {
    third.close()
    CaneyDropView.detach(from: thirdHost)
  }
  heard = []
  let thirdInfo = DraggingStandIn(
    window: third, location: windowPoint(thirdHost, x: 20, yDown: 20), operations: .copy, pasteboard: files)
  let closedInside = inside!.performDragOperation(thirdInfo)
  insideDrop = nil
  inside = nil
  check(
    "a drop whose Dart closes the window and takes the view away is answered",
    closedInside && heard.map(\.kind) == [3, 4], "\(heard)")

  // At quit the engine ends Dart on NSApplicationWillTerminate, and AppKit closes the windows left after it: a window closing
  // then calls nothing. The notification is posted here as AppKit posts it, last, since every view calls nothing after it.
  let (last, lastHost) = makeWindow()
  _ = CaneyDropView.attach(to: lastHost, key: 60)
  heard = []
  NotificationCenter.default.post(name: NSApplication.willTerminateNotification, object: NSApp)
  last.close()
  check("a window closed after the app was told it terminates calls nothing", heard.isEmpty, "\(heard)")

  pastes()
}

func pastes() {
  func read(_ pasteboard: NSPasteboard, withText: Bool) -> (kind: UInt8, hasText: Bool, text: String, payload: Data) {
    // Through the C function, as Dart calls it.
    var length: Int64 = 0
    let buffer = pasteboard.name.rawValue.withCString { caneyRead($0, withText ? 1 : 0, &length) }!
    let data = Data(bytes: buffer, count: Int(length))
    free(buffer)
    let textLength = Int(data[2]) | Int(data[3]) << 8 | Int(data[4]) << 16 | Int(data[5]) << 24
    return (
      data[0], data[1] != 0, String(decoding: data[6..<(6 + textLength)], as: UTF8.self),
      data[(6 + textLength)...]
    )
  }
  func paths(_ data: Data) -> [String] {
    data.split(separator: 0).map { String(decoding: $0, as: UTF8.self) }
  }

  let withNames = put(pasteboards[3]) {
    $0.writeObjects([fileA as NSURL, fileB as NSURL])
    $0.setString("a.txt\rÑandú 日本 ✓.txt", forType: .string)
  }
  var got = read(withNames, withText: false)
  check(
    "files are pasted with their paths, and the text beside them given to judge",
    got.kind == 1 && paths(got.payload) == [fileA.path, fileB.path] && got.text == "a.txt\rÑandú 日本 ✓.txt"
      && got.hasText, "\(got)")
  // Swift's == holds canonically equal strings equal; Dart compares the bytes, and the paths come decomposed.
  check(
    "the text is given decomposed, as the paths are, so Dart's comparison of names matches a precomposed name",
    Array(got.text.utf8) == Array("a.txt\rÑandú 日本 ✓.txt".decomposedStringWithCanonicalMapping.utf8)
      && Array(fileB.path.utf8) == Array(fileB.path.decomposedStringWithCanonicalMapping.utf8),
    "\(Array(got.text.utf8))")

  let image = NSImage(size: NSSize(width: 3, height: 2))
  image.lockFocus()
  NSColor.red.setFill()
  NSRect(x: 0, y: 0, width: 3, height: 2).fill()
  image.unlockFocus()
  let tiff = image.tiffRepresentation!
  let png = NSBitmapImageRep(data: tiff)!.representation(using: .png, properties: [:])!

  let pngBoard = put(pasteboards[4]) { $0.setData(png, forType: .png); $0.setData(tiff, forType: .tiff) }
  got = read(pngBoard, withText: false)
  check("a PNG is pasted as it is", got.kind == 2 && got.payload == png && !got.hasText)

  let tiffBoard = put(pasteboards[5]) { $0.setData(tiff, forType: .tiff) }
  got = read(tiffBoard, withText: false)
  check("a TIFF is pasted as it is, for a PNG later", got.kind == 3 && got.payload == tiff)
  var length: Int64 = 0
  let made = tiff.withUnsafeBytes { caneyPng($0.bindMemory(to: UInt8.self).baseAddress, Int64(tiff.count), &length) }
  let madePng = made.map { Data(bytes: $0, count: Int(length)) }
  if let made = made { free(made) }
  let decoded = madePng.flatMap { NSBitmapImageRep(data: $0) }
  let original = NSBitmapImageRep(data: tiff)!
  let made0 = decoded?.colorAt(x: 0, y: 0)?.usingColorSpace(.sRGB)
  let given0 = original.colorAt(x: 0, y: 0)?.usingColorSpace(.sRGB)
  let same =
    made0 != nil && given0 != nil
    && abs(made0!.redComponent - given0!.redComponent) < 0.02
    && abs(made0!.greenComponent - given0!.greenComponent) < 0.02
    && abs(made0!.blueComponent - given0!.blueComponent) < 0.02
  check(
    "the PNG made of a TIFF is a PNG of the same picture",
    madePng?.starts(with: [0x89, 0x50, 0x4E, 0x47]) == true
      && decoded?.pixelsWide == original.pixelsWide && decoded?.pixelsHigh == original.pixelsHigh
      && same,
    "\(String(describing: decoded)) \(String(describing: made0)) \(String(describing: given0))")
  let notTiff = Data([1, 2, 3])
  let none = notTiff.withUnsafeBytes { caneyPng($0.bindMemory(to: UInt8.self).baseAddress, 3, &length) }
  check("bytes that are no picture give no PNG", none == nil)

  _ = put(tiffBoard) { $0.setData(tiff, forType: .tiff); $0.setString("cells", forType: .string) }
  got = read(tiffBoard, withText: false)
  check("text beside a picture: the picture is said, not given", got.kind == 3 && got.hasText && got.payload.isEmpty)
  got = read(tiffBoard, withText: true)
  check("and given when asked for", got.kind == 3 && got.payload == tiff)

  got = read(put(pasteboards[2]) { $0.setString("words", forType: .string) }, withText: true)
  check("text alone: nothing to give, text said", got.kind == 0 && got.hasText && got.payload.isEmpty)
  got = read(put(pasteboards[2]) { _ in }, withText: true)
  check("an empty pasteboard: nothing", got.kind == 0 && !got.hasText)

  let table = CaneyFilesTable.functions(attach: { _, _, _ in 0 }, detach: { _, _ in })
  check(
    "the table names ten functions, each an address",
    Set(table.keys) == [
      "start", "stop", "mainThread", "attach", "detach", "read", "png", "clipState", "clipRead", "clipWrite",
    ]
      && table.values.allSatisfy { $0 != 0 })
  let mainThread = unsafeBitCast(table["mainThread"]!, to: (@convention(c) () -> Int32).self)
  check("its main-thread call answers on the main thread", mainThread() == 1)
}

run()
clipboardChecks(fileA, fileB)
for pasteboard in pasteboards { pasteboard.releaseGlobally() }
noticeChecks()
checkOrders()
try? FileManager.default.removeItem(at: folder)
print("DONE \(passed) passed, \(failed) failed")
exit(failed == 0 ? 0 : 1)
