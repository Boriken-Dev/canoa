import AppKit

/// A drag as AppKit gives it to a destination: a location in the window, the source's operations and a pasteboard. Shared by the
/// native checks (`main.swift`) and the test app's runner, which calls caney's drop views with it.
final class DraggingStandIn: NSObject, NSDraggingInfo {
  init(window: NSWindow?, location: NSPoint, operations: NSDragOperation, pasteboard: NSPasteboard) {
    draggingDestinationWindow = window
    draggingLocation = location
    draggingSourceOperationMask = operations
    draggingPasteboard = pasteboard
  }

  let draggingDestinationWindow: NSWindow?
  var draggingLocation: NSPoint
  var draggingSourceOperationMask: NSDragOperation
  let draggingPasteboard: NSPasteboard
  var draggedImageLocation: NSPoint { draggingLocation }
  var draggedImage: NSImage? { nil }
  var draggingSource: Any? { nil }
  var draggingSequenceNumber: Int { 1 }
  var draggingFormation: NSDraggingFormation = .default
  var animatesToDestination = false
  var numberOfValidItemsForDrop = 1
  var springLoadingHighlight: NSSpringLoadingHighlight { .none }

  func slideDraggedImage(to screenPoint: NSPoint) {}

  func enumerateDraggingItems(
    options enumOpts: NSDraggingItemEnumerationOptions = [], for view: NSView?,
    classes classArray: [AnyClass], searchOptions: [NSPasteboard.ReadingOptionKey: Any] = [:],
    using block: (NSDraggingItem, Int, UnsafeMutablePointer<ObjCBool>) -> Void
  ) {}

  func resetSpringLoading() {}
}
