import 'dart:io';

/// Why a test that stands in for an agent may not use the folder [variable] names, or null when it may. The stand-in writes a login
/// and session files there, and the host library reads the variable of its own process, so it has to be set before the test starts:
/// to a folder below the temporary one. Any other may hold a person's login.
String? ownFolderMissing(String variable) {
  final named = Platform.environment[variable] ?? '';
  if (named.isEmpty) return '$variable names an empty folder below the temporary one';
  final folder = Directory(named);
  if (!folder.existsSync()) return '$variable names $named, which is not there';
  if (!_real(folder).startsWith('${_real(Directory.systemTemp)}/')) {
    return '$variable names $named, which is not below the temporary folder and may hold a person\'s login';
  }
  return null;
}

String _real(Directory folder) {
  final path = folder.resolveSymbolicLinksSync().replaceAll(r'\', '/');
  return Platform.isWindows ? path.toLowerCase() : path;
}
