import 'dart:convert';
import 'dart:ffi';
import 'dart:io';

import 'own_environment.dart' show notForATest;

/// Changes this process's own environment, which a host run in the process reads and hands to what it starts.
///
/// `Platform.environment` does not change: Dart keeps what its first read found, which comes before a test file's
/// configuration runs, and hands that copy to the programs it starts itself. `tools/test.py` gives those the same.
void ownEnvironment() {
  for (final name in ownVariables().keys.where(notForATest)) {
    _set(name, null);
  }
  _set('CANOA_CREDENTIAL_STORE', 'memory');
}

/// Gives this process, and so a host run in it, homes under [folder] and a `PATH` of the system's folders alone. A host
/// offers the agents it finds installed and asks each for its models: it is to find none of the person's.
void ownPrograms(String folder) {
  for (final (name, path) in [
    ('HOME', folder),
    ('USERPROFILE', folder),
    ('APPDATA', '$folder/AppData/Roaming'),
    ('LOCALAPPDATA', '$folder/AppData/Local'),
  ]) {
    Directory(path).createSync(recursive: true);
    _set(name, path);
  }
  final windows = Platform.environment['SystemRoot'];
  _set('PATH', Platform.isWindows ? '$windows\\System32;$windows' : '/usr/bin:/bin');
}

/// This process's variables as the system holds them now, which is what a host run in the process reads.
Map<String, String> ownVariables() => Map.fromEntries([
  for (final entry in Platform.isWindows ? _windowsEntries() : _posixEntries())
    // An entry that starts with `=` is a Windows drive's current folder, which is no variable.
    if (entry.indexOf('=') case final at when at > 0) MapEntry(entry.substring(0, at), entry.substring(at + 1)),
]);

List<String> _windowsEntries() {
  final kernel = DynamicLibrary.open('kernel32.dll');
  final strings = kernel.lookupFunction<Pointer<Uint16> Function(), Pointer<Uint16> Function()>('GetEnvironmentStringsW');
  final free = kernel.lookupFunction<Int32 Function(Pointer<Uint16>), int Function(Pointer<Uint16>)>('FreeEnvironmentStringsW');
  final block = strings();
  final entries = <String>[];
  // The block is one `name=value` after another, each ended by a zero, and an empty one at the end.
  for (var at = 0; block[at] != 0; at++) {
    final entry = <int>[];
    for (; block[at] != 0; at++) {
      entry.add(block[at]);
    }
    entries.add(String.fromCharCodes(entry));
  }
  free(block);
  return entries;
}

List<String> _posixEntries() {
  final environ = DynamicLibrary.process().lookup<Pointer<Pointer<Uint8>>>('environ').value;
  final entries = <String>[];
  for (var at = 0; environ[at] != nullptr; at++) {
    final entry = <int>[];
    for (var i = 0; environ[at][i] != 0; i++) {
      entry.add(environ[at][i]);
    }
    entries.add(utf8.decode(entry, allowMalformed: true));
  }
  return entries;
}

/// Changes this process's own environment by [changes] (null removes a variable), returning the previous values so
/// [restoreProcessEnvironment] can put them back.
Map<String, String?> setProcessEnvironment(Map<String, String?> changes) {
  final current = ownVariables();
  final previous = <String, String?>{};
  for (final MapEntry(:key, :value) in changes.entries) {
    final existing = _findKey(current, key);
    previous[existing ?? key] = existing == null ? null : current[existing];
    _set(key, value);
  }
  return previous;
}

/// Restores a snapshot returned by [setProcessEnvironment].
void restoreProcessEnvironment(Map<String, String?> previous) {
  for (final MapEntry(:key, :value) in previous.entries) {
    _set(key, value);
  }
}

String? _findKey(Map<String, String> env, String name) {
  if (env.containsKey(name)) return name;
  if (!Platform.isWindows) return null;
  final upper = name.toUpperCase();
  for (final key in env.keys) {
    if (key.toUpperCase() == upper) return key;
  }
  return null;
}

/// Sets [name] to [value], or takes it away with null.
void _set(String name, String? value) => Platform.isWindows ? _setWindows(name, value) : _setPosix(name, value);

void _setWindows(String name, String? value) {
  final kernel = DynamicLibrary.open('kernel32.dll');
  final alloc = kernel.lookupFunction<Pointer<Uint16> Function(Uint32, IntPtr), Pointer<Uint16> Function(int, int)>('LocalAlloc');
  final free = kernel.lookupFunction<Pointer<Void> Function(Pointer<Uint16>), Pointer<Void> Function(Pointer<Uint16>)>('LocalFree');
  final set = kernel.lookupFunction<Int32 Function(Pointer<Uint16>, Pointer<Uint16>), int Function(Pointer<Uint16>, Pointer<Uint16>)>('SetEnvironmentVariableW');
  Pointer<Uint16> wide(String text) {
    // 0x40 is LPTR: fixed memory, zeroed, so the text ends in a zero.
    final at = alloc(0x40, (text.codeUnits.length + 1) * 2);
    at.asTypedList(text.codeUnits.length).setAll(0, text.codeUnits);
    return at;
  }

  final key = wide(name);
  final text = value == null ? nullptr.cast<Uint16>() : wide(value);
  final done = set(key, text);
  free(key);
  if (value != null) free(text);
  if (done == 0) throw StateError('$name could not be changed in the test process');
}

void _setPosix(String name, String? value) {
  final process = DynamicLibrary.process();
  final alloc = process.lookupFunction<Pointer<Uint8> Function(IntPtr), Pointer<Uint8> Function(int)>('malloc');
  final free = process.lookupFunction<Void Function(Pointer<Uint8>), void Function(Pointer<Uint8>)>('free');
  Pointer<Uint8> narrow(String text) {
    final bytes = utf8.encode(text);
    final at = alloc(bytes.length + 1);
    at.asTypedList(bytes.length + 1)
      ..setAll(0, bytes)
      ..[bytes.length] = 0;
    return at;
  }

  final key = narrow(name);
  if (value == null) {
    process.lookupFunction<Int32 Function(Pointer<Uint8>), int Function(Pointer<Uint8>)>('unsetenv')(key);
  } else {
    final text = narrow(value);
    process.lookupFunction<Int32 Function(Pointer<Uint8>, Pointer<Uint8>, Int32), int Function(Pointer<Uint8>, Pointer<Uint8>, int)>('setenv')(key, text, 1);
    free(text);
  }
  free(key);
}
