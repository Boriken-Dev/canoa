// The named parameters are public and the fields private, so the constructor assigns them in its initializer list.
// ignore_for_file: prefer_initializing_formals
import 'dart:convert';
import 'dart:typed_data';

import 'package:file_selector/file_selector.dart' show XFile;

/// A file the person picked, read through [read] rather than through the address the platform's picker made for it. A browser's
/// picker hands over a `blob:` address that the stock reader fetches with a request, which a page whose policy allows requests
/// only to its own origin refuses before any byte arrives; [read] holds the selected `File` itself.
final class PickedXFile extends XFile {
  PickedXFile({required String name, required int length, required Future<Uint8List> Function() read, String? mimeType, DateTime? modified})
    : _name = name,
      _length = length,
      _read = read,
      _mimeType = mimeType,
      _modified = modified ?? DateTime.fromMillisecondsSinceEpoch(0),
      super('');

  final String _name;
  final int _length;
  final Future<Uint8List> Function() _read;
  final String? _mimeType;
  final DateTime _modified;

  @override
  String get name => _name;

  /// Empty: a browser's file has no place on any file system the page can name.
  @override
  String get path => '';

  @override
  String? get mimeType => _mimeType;

  @override
  Future<int> length() async => _length;

  @override
  Future<DateTime> lastModified() async => _modified;

  @override
  Future<Uint8List> readAsBytes() => _read();

  @override
  Future<String> readAsString({Encoding encoding = utf8}) async => encoding.decode(await _read());

  @override
  Stream<Uint8List> openRead([int? start, int? end]) async* {
    final bytes = await _read();
    yield start == null && end == null ? bytes : Uint8List.sublistView(bytes, start ?? 0, end ?? bytes.length);
  }
}
