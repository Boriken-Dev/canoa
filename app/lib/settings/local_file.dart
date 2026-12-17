/// A file on the device the application runs on, which a form asks the person to pick: the computer or phone in their hands, not the
/// host's. Desktop and web pick it the same way, and what is read is handed on as base64 text.
library;

import 'dart:convert';
import 'dart:typed_data';

import 'package:file_selector/file_selector.dart';

/// A file the person picked.
typedef PickedFile = ({String name, Uint8List bytes});

/// Asks the person for one file of their own device; null when they chose none.
Future<PickedFile?> pickLocalFile() async {
  final file = await openFile();
  if (file == null) return null;
  return (name: file.name, bytes: await file.readAsBytes());
}

/// What picks the file: the system's dialog, which a test replaces with one that answers at once.
Future<PickedFile?> Function() localFilePicker = pickLocalFile;

/// [file]'s bytes as the text a control method carries.
String fileValue(PickedFile file) => base64Encode(file.bytes);
