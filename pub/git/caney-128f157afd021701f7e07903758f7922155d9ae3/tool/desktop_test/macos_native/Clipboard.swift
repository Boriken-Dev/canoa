// Checks the clipboard of every kind (macos/caney/Sources/caney/CaneyClipboard.swift) on pasteboards of the check's own names, through
// the C functions Dart calls. The general pasteboard is not named here: no name must reach none.
import AppKit

// Offers a text it is asked for as it is read, and then does [asked]: another program copies between two kinds of one read.
private final class Between: NSObject, NSPasteboardItemDataProvider {
  init(_ asked: @escaping (Between) -> Void) { self.asked = asked }
  let asked: (Between) -> Void
  func pasteboard(_ pasteboard: NSPasteboard?, item: NSPasteboardItem, provideDataForType type: NSPasteboard.PasteboardType) {
    item.setString("before", forType: type)
    asked(self)
  }
  func put(on board: NSPasteboard) {
    let item = NSPasteboardItem()
    item.setDataProvider(self, forTypes: [.string])
    item.setString("<b>before</b>", forType: .html)
    board.clearContents()
    board.writeObjects([item])
  }
}

private func parts(_ data: Data) -> [UInt8: (tooLarge: Bool, bytes: Data)] {
  var found: [UInt8: (tooLarge: Bool, bytes: Data)] = [:]
  let bytes = [UInt8](data)
  var at = 1
  while at + 10 <= bytes.count {
    let count = bytes[(at + 2)..<(at + 10)].reversed().reduce(0) { $0 << 8 | Int($1) }
    found[bytes[at]] = (bytes[at + 1] != 0, Data(bytes[(at + 10)..<(at + 10 + count)]))
    at += 10 + count
  }
  return found
}

private func part(_ kind: UInt8, _ bytes: Data) -> Data {
  var out = Data([kind, 0])
  withUnsafeBytes(of: UInt64(bytes.count).littleEndian) { out.append(contentsOf: $0) }
  return out + bytes
}

func clipboardChecks(_ fileA: URL, _ fileB: URL) {
  let board = pasteboards[0]
  let name = board.name.rawValue
  func state(_ last: Int64) -> (count: Int64, kinds: Int32) {
    var count: Int64 = 0
    let kinds = name.withCString { caneyClipState($0, last, &count) }
    return (count, kinds)
  }
  func read(_ mask: Int32 = 15, most: Int64 = 1 << 26, alsoPrivate: Bool = false) -> Data {
    var length: Int64 = 0
    let buffer = name.withCString { caneyClipRead($0, mask, most, alsoPrivate ? 1 : 0, &length) }!
    defer { free(buffer) }
    return Data(bytes: buffer, count: Int(length))
  }
  func write(_ parts: Data, isPrivate: Bool = false) -> Int64 {
    let bytes = [UInt8](parts)
    return name.withCString { caneyClipWrite($0, bytes, Int64(bytes.count), isPrivate ? 1 : 0) }
  }

  // No name, and an empty one.
  var count: Int64 = 0
  var length: Int64 = 0
  let text = [UInt8](part(0, Data("x".utf8)))
  check(
    "clipboard: no name is no pasteboard, not the general one",
    caneyClipState(nil, -1, &count) == -1 && count == -1 && caneyClipRead(nil, 15, 100, 1, &length) == nil
      && caneyClipWrite(nil, text, Int64(text.count), 0) == -1 && caneyRead(nil, 1, &length) == nil)
  check(
    "clipboard: nor is an empty one",
    "".withCString {
      caneyClipState($0, -1, &count) == -1 && caneyClipRead($0, 15, 100, 1, &length) == nil
        && caneyClipWrite($0, text, Int64(text.count), 0) == -1 && caneyRead($0, 1, &length) == nil
    })

  _ = put(board) { $0.setString("caf\u{e9}", forType: .string); $0.setString("<b>x</b>", forType: .html) }
  let first = state(-1)
  check("clipboard: the kinds are told", first.kinds == 3, "\(first)")
  check("clipboard: nothing new is told as nothing", state(first.count).kinds == -1)
  _ = put(board) { $0.setString("again", forType: .string) }
  check("clipboard: another copy has another count", state(first.count).kinds == 1 && state(first.count).count != first.count)

  for type in ["org.nspasteboard.ConcealedType", "org.nspasteboard.TransientType"] {
    _ = put(board) {
      $0.setString("secret", forType: .string)
      $0.setData(Data(), forType: NSPasteboard.PasteboardType(type))
    }
    check("clipboard: \(type) is told as private", state(-1).kinds == 17, "\(state(-1))")
    check("clipboard: ... and not read", read() == Data([1]))
    check("clipboard: ... unless asked for", parts(read(alsoPrivate: true))[0]?.bytes == Data("secret".utf8))
  }

  let png = Data([0x89, 0x50, 0x4E, 0x47, 1, 2, 3])
  let paths = Data("\(fileA.path)\0\(fileB.path)\0".utf8)
  let all = part(0, Data("caf\u{e9}".utf8)) + part(1, Data("<i>y</i>".utf8)) + part(2, png) + part(4, paths)
  let wrote = write(all)
  check("clipboard: a write has the count of what is there", wrote == state(-1).count && state(-1).kinds == 15, "\(wrote) \(state(-1))")
  check(
    "clipboard: another program reads each kind",
    board.string(forType: .string) == "caf\u{e9}" && board.string(forType: .html) == "<i>y</i>" && board.data(forType: .png) == png)
  let urls = board.readObjects(forClasses: [NSURL.self], options: [.urlReadingFileURLsOnly: true]) as? [URL] ?? []
  check("clipboard: ... and both files", urls.map(\.path) == [fileA.path, fileB.path], "\(urls)")
  let got = parts(read())
  check(
    "clipboard: a read has each kind",
    got[0]?.bytes == Data("caf\u{e9}".utf8) && got[1]?.bytes == Data("<i>y</i>".utf8) && got[2]?.bytes == png
      && got[4]?.bytes.split(separator: 0).count == 2, "\(got)")
  let some = parts(read(1 | 2, most: 6))
  check(
    "clipboard: only what is asked for, and what is too large left out",
    Set(some.keys) == [0, 1] && some[0]?.tooLarge == false && some[1]?.tooLarge == true && some[1]?.bytes.isEmpty == true, "\(some)")

  let before = state(-1).count
  check("clipboard: parts that are not whole are refused", write(all.dropLast(3)) == -1 && write(Data([0])) == -1 && write(Data()) == -1)
  check("clipboard: ... and what was there is there", state(-1).count == before && board.string(forType: .string) == "caf\u{e9}")
  Between { _ in
    _ = put(board) {
      $0.setString("secret", forType: .html)
      $0.setData(Data(), forType: NSPasteboard.PasteboardType("org.nspasteboard.ConcealedType"))
    }
  }.put(on: board)
  check("clipboard: what a password manager copies while a read goes on is not given as what was there", read() == Data([1]), "\(parts(read()))")
  Between { _ in board.addTypes([NSPasteboard.PasteboardType("org.nspasteboard.ConcealedType")], owner: nil) }.put(on: board)
  let added = state(-1).count
  check("clipboard: nor is one whose mark comes while it goes on", read() == Data([1]) && state(-1).count == added, "\(parts(read()))")
  Between { $0.put(on: board) }.put(on: board)
  length = 0
  check(
    "clipboard: one that changes again and again is refused",
    name.withCString { caneyClipRead($0, 15, 1 << 26, 0, &length) } == nil)

  _ = write(part(0, Data("secret".utf8)), isPrivate: true)
  check("clipboard: a private write has its mark", state(-1).kinds == 17)
}
