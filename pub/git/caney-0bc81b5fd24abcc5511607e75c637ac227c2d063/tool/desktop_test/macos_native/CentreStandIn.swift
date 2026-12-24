import Foundation
import UserNotifications

#if canImport(caney)
  import caney
#endif

/// The notification centre as caney's notices see it (`CaneyNoticeCentre`), in memory: it shows nothing and asks the person
/// nothing. It answers on a thread of its own, as the real centre does, and calls its delegate as the centre calls it, with
/// notifications and responses made through UserNotifications' own constructors. Shared by the native checks (`Notices.swift`)
/// and the test app's runner.
final class CentreStandIn: NSObject, CaneyNoticeCentre {
  weak var delegate: UNUserNotificationCenterDelegate?
  /// `UNAuthorizationStatus`, `UNNotificationSetting` and `UNAlertStyle` raw values.
  var status = 0
  var alerts = 2
  var style = 1
  /// What `requestAuthorization` fails with, or nil: it then grants.
  var askFails: Error?
  /// Whether the person refuses when asked: denied, with [askFails] beside it when set.
  var refuses = false
  /// What `add` fails with, or nil.
  var addFails: Error?
  /// Whether an added request is presented through the delegate at once, as the centre does while the app is active.
  var presentsAdded = false
  /// Every call, in order: `settings`, `request`, `add:<identifier>`, `remove:<identifiers>`, `identifiers`.
  private(set) var calls: [String] = []
  /// The requests added and not removed, by identifier.
  private(set) var requests: [String: UNNotificationRequest] = [:]
  /// What the delegate answered for each request presented, as raw `UNNotificationPresentationOptions`.
  private(set) var presented: [String: UInt] = [:]
  private let lock = NSLock()
  private let queue = DispatchQueue(label: "caney.check.centre")

  private func record(_ call: String) {
    lock.lock()
    calls.append(call)
    lock.unlock()
  }

  func reset() {
    lock.lock()
    calls = []
    presented = [:]
    lock.unlock()
  }

  func callsNow() -> [String] {
    lock.lock()
    defer { lock.unlock() }
    return calls
  }

  func presentedNow(_ identifier: String) -> UInt? {
    lock.lock()
    defer { lock.unlock() }
    return presented[identifier]
  }

  func readSettings(_ done: @escaping (Int, Int, Int) -> Void) {
    record("settings")
    let answer = (status, alerts, style)
    queue.async { done(answer.0, answer.1, answer.2) }
  }

  func requestAuthorization(_ done: @escaping (Error?) -> Void) {
    record("request")
    let failure = askFails
    if refuses { status = 1 } else if failure == nil { status = 2 }
    queue.async { done(failure) }
  }

  func add(_ request: UNNotificationRequest, _ done: @escaping (Error?) -> Void) {
    record("add:\(request.identifier)")
    let failure = addFails
    if failure == nil {
      lock.lock()
      requests[request.identifier] = request
      lock.unlock()
    }
    let present = presentsAdded && failure == nil
    queue.async {
      done(failure)
      if present { self.present(request) }
    }
  }

  func remove(_ identifiers: [String]) {
    record("remove:\(identifiers.joined(separator: ","))")
    lock.lock()
    for identifier in identifiers { requests.removeValue(forKey: identifier) }
    lock.unlock()
  }

  func identifiers(_ done: @escaping ([String]) -> Void) {
    record("identifiers")
    lock.lock()
    let all = Array(requests.keys)
    lock.unlock()
    queue.async { done(all) }
  }

  /// The object the delegate is given as its centre: allocated and never initialized, since caney only passes it on.
  static let centreObject =
    (UNUserNotificationCenter.self as AnyObject).perform(NSSelectorFromString("alloc"))!.takeRetainedValue()
    as! UNUserNotificationCenter

  static func notification(_ request: UNNotificationRequest) -> UNNotification {
    (UNNotification.self as AnyObject).perform(
      NSSelectorFromString("notificationWithRequest:date:"), with: request, with: Date())!
      .takeUnretainedValue() as! UNNotification
  }

  static func request(_ identifier: String) -> UNNotificationRequest {
    let content = UNMutableNotificationContent()
    content.title = "someone else's"
    return UNNotificationRequest(identifier: identifier, content: content, trigger: nil)
  }

  /// Presents [request] through the delegate, from the centre's thread, and keeps the options it answers.
  func present(_ request: UNNotificationRequest, then: ((UInt) -> Void)? = nil) {
    let note = Self.notification(request)
    queue.async {
      guard let delegate = self.delegate else { return }
      delegate.userNotificationCenter?(Self.centreObject, willPresent: note) { options in
        self.lock.lock()
        self.presented[request.identifier] = options.rawValue
        self.lock.unlock()
        then?(options.rawValue)
      }
    }
  }

  /// The person chooses the notification [identifier] (`action` the default action, or the dismiss action), told to the delegate
  /// from the centre's thread; [then] runs when the delegate calls its completion.
  func respond(_ identifier: String, action: String = UNNotificationDefaultActionIdentifier, then: (() -> Void)? = nil) {
    lock.lock()
    let request = requests[identifier] ?? Self.request(identifier)
    lock.unlock()
    let note = Self.notification(request)
    let response =
      (UNNotificationResponse.self as AnyObject).perform(
        NSSelectorFromString("responseWithNotification:actionIdentifier:"), with: note, with: action)!
      .takeUnretainedValue() as! UNNotificationResponse
    queue.async {
      guard let delegate = self.delegate else { return }
      delegate.userNotificationCenter?(Self.centreObject, didReceive: response) { then?() }
    }
  }
}

/// A delegate the app set before caney's: it records what reaches it and answers a list for what it is asked to present.
final class AppsOwnDelegate: NSObject, UNUserNotificationCenterDelegate {
  private let lock = NSLock()
  private var _heard: [String] = []

  var heard: [String] {
    lock.lock()
    defer { lock.unlock() }
    return _heard
  }

  func userNotificationCenter(
    _ center: UNUserNotificationCenter, willPresent notification: UNNotification,
    withCompletionHandler done: @escaping (UNNotificationPresentationOptions) -> Void
  ) {
    lock.lock()
    _heard.append("present:\(notification.request.identifier)")
    lock.unlock()
    done([.list])
  }

  func userNotificationCenter(
    _ center: UNUserNotificationCenter, didReceive response: UNNotificationResponse,
    withCompletionHandler done: @escaping () -> Void
  ) {
    lock.lock()
    _heard.append("receive:\(response.notification.request.identifier)")
    lock.unlock()
    done()
  }
}
