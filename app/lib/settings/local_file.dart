/// A file on the device the application runs on, which a form asks the person to pick: the computer or phone in their hands, not the
/// host's. Desktop and web pick it the same way, and what is read is handed on as base64 text.
library;

import 'dart:convert';
import 'dart:typed_data';

import '../chat/pick_files.dart';

/// A file the person picked.
typedef PickedFile = ({String name, Uint8List bytes});

/// Asks the person for one file of their own device; null when they chose none. It is the chat's picker, which in a browser reads the
/// chosen `File` itself: the stock one reads through a `blob:` address that the served page's policy refuses.
Future<PickedFile?> pickLocalFile() async {
  final files = await pickFiles();
  if (files.isEmpty) return null;
  final file = files.first;
  return (name: file.name, bytes: await file.readAsBytes());
}

/// What picks the file: the system's dialog, which a test replaces with one that answers at once.
Future<PickedFile?> Function() localFilePicker = pickLocalFile;

/// [file]'s bytes as the text a control method carries.
String fileValue(PickedFile file) => base64Encode(file.bytes);

/// [bytes] long, in words: `812 B`, `3.4 KiB`, `1.2 MiB`.
String fileSize(int bytes) {
  if (bytes < 1024) return '$bytes B';
  if (bytes < 1024 * 1024) return '${(bytes / 1024).toStringAsFixed(1)} KiB';
  return '${(bytes / (1024 * 1024)).toStringAsFixed(1)} MiB';
}
