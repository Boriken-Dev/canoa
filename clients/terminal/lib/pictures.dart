import 'dart:async';
import 'dart:convert';
import 'dart:io';
import 'dart:typed_data';

import 'package:canoa_client/acp/local_agent.dart';
import 'package:canoa_client/chat/attachments.dart';

final class PictureTooLarge implements Exception {
  const PictureTooLarge();
}

Future<Attachment?> droppedPicture(String text, {String? folder}) async {
  final value = text.trim();
  if (value.isEmpty || value.contains(RegExp(r'[\r\n\x00]'))) return null;
  final String path;
  try {
    final quote = value[0];
    final String name;
    if (quote == "'" || quote == '"') {
      if (value.length < 2 || !value.endsWith(quote)) return null;
      name = value.substring(1, value.length - 1);
      if (name.contains(quote)) return null;
    } else {
      name = value.replaceAllMapped(RegExp(r'\\(\s)'), (match) => match[1]!);
    }
    if (name.toLowerCase().startsWith('file://')) {
      final uri = Uri.parse(name);
      if (uri.hasQuery || uri.hasFragment) return null;
      path = uri.toFilePath();
    } else {
      final file = File(name);
      final absolute = file.isAbsolute || folder == null
          ? file.absolute
          : File.fromUri(
              Directory(folder).absolute.uri.resolveUri(Uri.file(name)),
            );
      path = absolute.path;
    }
  } on FormatException {
    return null;
  } on ArgumentError {
    return null;
  } on UnsupportedError {
    return null;
  }

  return pictureAtPath(path);
}

Future<Attachment?> pictureAtPath(String path) async {
  final file = File(path);
  final name = file.uri.pathSegments.lastOrNull ?? '';
  final mime = imageTypeOf(name, null);
  if (mime == null) return null;
  try {
    if (!await file.exists()) return null;
    final bytes = await readLocalFile(path, maxBytes: maxAttachedImage + 1);
    if (_imageMime(bytes) != mime) return null;
    if (bytes.length > maxAttachedImage) throw const PictureTooLarge();
    return Attachment.image(name, mime, bytes, path: path);
  } on FileSystemException {
    return null;
  }
}

String? _imageMime(List<int> bytes) {
  bool has(List<int> magic, [int start = 0]) =>
      bytes.length >= start + magic.length &&
      magic.indexed.every((item) => bytes[start + item.$1] == item.$2);
  if (has(const [137, 80, 78, 71, 13, 10, 26, 10])) return 'image/png';
  if (has(const [255, 216, 255])) return 'image/jpeg';
  if (has('GIF87a'.codeUnits) || has('GIF89a'.codeUnits)) return 'image/gif';
  if (has('RIFF'.codeUnits) && has('WEBP'.codeUnits, 8)) return 'image/webp';
  return null;
}

typedef ClipboardReader = Future<List<int>?> Function();

Future<Attachment?> clipboardPicture(ClipboardReader read, String name) async {
  final bytes = await read();
  if (bytes == null) return null;
  if (bytes.length > maxAttachedImage) throw const PictureTooLarge();
  final mime = _imageMime(bytes);
  if (mime == null) return null;
  final extension = mime.substring('image/'.length);
  return Attachment.image('$name.$extension', mime, bytes);
}

/// Reads a clipboard image into memory using the tools supplied by the OS.
Future<List<int>?> readClipboardPicture() async {
  if (Platform.isWindows) {
    // Piped stdio uses CREATE_NO_WINDOW. Windows PowerShell supports Get-Clipboard -Format.
    return _clipboardCommand('powershell.exe', [
      '-NoLogo',
      '-NoProfile',
      '-NonInteractive',
      '-STA',
      '-Command',
      r'''
$ErrorActionPreference = 'Stop'
$image = Get-Clipboard -Format Image
if ($null -eq $image) { exit 1 }
$image.Save([Console]::OpenStandardOutput(), [Drawing.Imaging.ImageFormat]::Png)
$image.Dispose()
''',
    ]);
  }
  if (Platform.isMacOS) {
    final encoded = await _clipboardCommand('osascript', [
      '-l',
      'JavaScript',
      '-e',
      r'''
ObjC.import('AppKit');
function run() {
  const image = $.NSImage.alloc.initWithPasteboard($.NSPasteboard.generalPasteboard);
  if (image.isNil()) return '';
  const bitmap = $.NSBitmapImageRep.imageRepWithData(image.TIFFRepresentation);
  const png = bitmap.representationUsingTypeProperties($.NSBitmapImageFileTypePNG, $({}));
  return ObjC.unwrap(png.base64EncodedStringWithOptions(0));
}
''',
    ], limit: ((maxAttachedImage + 2) ~/ 3) * 4 + 2);
    if (encoded == null) return null;
    try {
      return base64Decode(ascii.decode(encoded).trim());
    } on FormatException {
      return null;
    }
  }
  if (Platform.isLinux) {
    for (final mime in ['image/png', 'image/jpeg', 'image/gif', 'image/webp']) {
      if (Platform.environment.containsKey('WAYLAND_DISPLAY')) {
        final wayland = await _clipboardCommand('wl-paste', [
          '--no-newline',
          '--type',
          mime,
        ]);
        if (wayland != null) return wayland;
      }
      if (Platform.environment.containsKey('DISPLAY')) {
        final x11 = await _clipboardCommand('xclip', [
          '-selection',
          'clipboard',
          '-o',
          '-t',
          mime,
        ]);
        if (x11 != null) return x11;
      }
    }
  }
  return null;
}

Future<List<int>?> _clipboardCommand(
  String program,
  List<String> args, {
  int limit = maxAttachedImage,
}) async {
  try {
    final child = await Process.start(program, args);
    final bytes = BytesBuilder(copy: false);
    var tooLarge = false;
    final done = Future.wait([
      child.stdout.forEach((chunk) {
        if (tooLarge) return;
        if (bytes.length + chunk.length > limit) {
          tooLarge = true;
          child.kill();
        } else {
          bytes.add(chunk);
        }
      }),
      child.stderr.drain<void>(),
      child.stdin.close(),
      child.exitCode,
    ]);
    final result = await done.timeout(
      const Duration(seconds: 3),
      onTimeout: () async {
        child.kill();
        await done;
        throw TimeoutException('Clipboard read');
      },
    );
    if (tooLarge) throw const PictureTooLarge();
    return result.last == 0 && bytes.isNotEmpty ? bytes.takeBytes() : null;
  } on ProcessException {
    return null;
  } on TimeoutException {
    return null;
  }
}
