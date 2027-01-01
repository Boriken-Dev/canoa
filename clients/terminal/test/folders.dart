import 'dart:io';

/// Deletes a test's folder once the host started in it has ended and closed its files, which its idle limit does.
Future<void> deleteFolder(Directory folder) async {
  final waited = Stopwatch()..start();
  while (folder.existsSync()) {
    try {
      folder.deleteSync(recursive: true);
    } on FileSystemException {
      if (waited.elapsed > const Duration(seconds: 15)) return;
      await Future<void>.delayed(const Duration(milliseconds: 200));
    }
  }
}
