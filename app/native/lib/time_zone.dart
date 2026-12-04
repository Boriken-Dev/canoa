import 'dart:ffi';
import 'dart:io';

import 'package:ffi/ffi.dart';

/// The system's IANA time zone when the platform exposes its name.
String? localTimeZone() {
  if (Platform.isWindows) return _windowsTimeZone();
  if (!Platform.isLinux && !Platform.isMacOS) return null;
  final tz = Platform.environment['TZ'];
  if (tz != null) return _zoneName(tz.startsWith(':') ? tz.substring(1) : tz);
  try {
    return _zoneName(File('/etc/localtime').resolveSymbolicLinksSync());
  } on FileSystemException {
    return null;
  }
}

String? _zoneName(String value) {
  const marker = '/zoneinfo/';
  final at = value.lastIndexOf(marker);
  final name = at < 0 ? value : value.substring(at + marker.length);
  if (name == 'UTC' || name == 'GMT') return name;
  return RegExp(r'^[A-Za-z_+-]+(?:/[A-Za-z0-9_+-]+)+$').hasMatch(name) &&
          name != 'Etc/Unknown'
      ? name
      : null;
}

String? _windowsTimeZone() {
  final root = Platform.environment['SystemRoot'];
  if (root == null) return null;
  try {
    final icu = DynamicLibrary.open('$root\\System32\\icu.dll');
    final read = icu
        .lookupFunction<
          Int32 Function(Pointer<Uint16>, Int32, Pointer<Int32>),
          int Function(Pointer<Uint16>, int, Pointer<Int32>)
        >('ucal_getDefaultTimeZone');
    return using((arena) {
      const capacity = 128;
      final text = arena<Uint16>(capacity);
      final status = arena<Int32>();
      status.value = 0;
      final length = read(text, capacity, status);
      if (status.value > 0 || length <= 0 || length >= capacity) return null;
      return _zoneName(String.fromCharCodes(text.asTypedList(length)));
    });
  } on ArgumentError {
    return null;
  }
}
