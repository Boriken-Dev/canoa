import 'dart:js_interop';

@JS('Intl.DateTimeFormat')
extension type _DateTimeFormat._(JSObject _) implements JSObject {
  external _DateTimeFormat();
  external _DateTimeOptions resolvedOptions();
}

extension type _DateTimeOptions(JSObject _) implements JSObject {
  external JSString? get timeZone;
}

/// The browser's IANA time zone, if available.
String? localTimeZone() => _DateTimeFormat().resolvedOptions().timeZone?.toDart;
