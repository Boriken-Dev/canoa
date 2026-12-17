import 'package:file_selector/file_selector.dart' show XFile, openFiles;

/// The files the person picks with the platform's own dialog.
Future<List<XFile>> pickFiles() => openFiles();
