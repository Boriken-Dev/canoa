import 'dart:convert';
import 'dart:typed_data';

import 'package:caney/window_files.dart' show WindowFile;

/// A file as a window gives it, with its text as bytes; [path] is null as in a browser unless a test names one.
final class TextWindowFile implements WindowFile {
  TextWindowFile(this.name, String text, {this.mimeType = 'text/plain', this.path}) : _bytes = utf8.encode(text);

  /// A file of [bytes] that are no text.
  TextWindowFile.bytes(this.name, this._bytes, {this.mimeType, this.path});

  /// The file on a desktop at [path], named by its last part; its bytes are not read here.
  TextWindowFile.at(String this.path) : name = path.split(RegExp(r'[/\\]')).last, mimeType = null, _bytes = Uint8List(0);

  final Uint8List _bytes;

  @override
  final String name;

  @override
  final String? mimeType;

  @override
  final String? path;

  @override
  int? get size => _bytes.length;

  @override
  Future<Uint8List> readAsBytes() async => _bytes;
}
