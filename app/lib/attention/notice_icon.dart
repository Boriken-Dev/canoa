import 'dart:io';
import 'dart:typed_data';
import 'dart:ui' as ui;

import 'package:flutter/painting.dart';

import '../brand.dart';
import '../theme/canoa_mark.dart';
import '../theme/look.dart' show brandColor;

/// The sizes of the icon's `.ico` entries: Windows picks the one nearest what it draws at the display's scaling.
const List<int> noticeIconSizes = [16, 20, 24, 32, 40, 48];

/// The brand's mark at [size] pixels square in [color], on a clear background, as PNG bytes.
Future<Uint8List> renderMarkPng(Color color, int size) async {
  final recorder = ui.PictureRecorder();
  final canvas = Canvas(recorder);
  CanoaMarkPainter(color).paint(canvas, Size.square(size.toDouble()));
  final picture = recorder.endRecording();
  try {
    final image = await picture.toImage(size, size);
    try {
      final bytes = await image.toByteData(format: ui.ImageByteFormat.png);
      if (bytes == null) throw StateError('the mark could not be encoded');
      return bytes.buffer.asUint8List();
    } finally {
      image.dispose();
    }
  } finally {
    picture.dispose();
  }
}

/// An `.ico` holding one PNG for each of [entries] (size and bytes): the form Windows takes for an icon file.
Uint8List icoOf(List<(int, Uint8List)> entries) {
  final header = ByteData(6 + 16 * entries.length)
    ..setUint16(2, 1, Endian.little)
    ..setUint16(4, entries.length, Endian.little);
  var offset = header.lengthInBytes;
  for (final (index, (size, png)) in entries.indexed) {
    final at = 6 + 16 * index;
    header
      ..setUint8(at, size >= 256 ? 0 : size)
      ..setUint8(at + 1, size >= 256 ? 0 : size)
      ..setUint16(at + 4, 1, Endian.little)
      ..setUint16(at + 6, 32, Endian.little)
      ..setUint32(at + 8, png.length, Endian.little)
      ..setUint32(at + 12, offset, Endian.little);
    offset += png.length;
  }
  final out = BytesBuilder(copy: false)..add(header.buffer.asUint8List());
  for (final (_, png) in entries) {
    out.add(png);
  }
  return out.toBytes();
}

/// The icon of the brand's mark in [color], as an `.ico`.
Future<Uint8List> renderNoticeIcon(Color color) async =>
    icoOf([for (final size in noticeIconSizes) (size, await renderMarkPng(color, size))]);

/// Writes the icon Windows shows beside the app's name on its notices: the brand's mark in the accent the dark look uses (it
/// reads on a light and a dark toast alike), and gives its path. The build's own icon is compiled into the program, and the one
/// it carries as an asset is the default brand's, so the mark is drawn here. The file is kept in [folder] under the accent's
/// name, so asking again reuses it.
Future<String> writeNoticeIcon({Directory? folder}) async {
  final color = brandColor(Brand.accentOnDarkHex);
  final where = folder ?? Directory('${Directory.systemTemp.path}${Platform.pathSeparator}${Brand.id}-notice');
  await where.create(recursive: true);
  final name = 'mark-${(color.toARGB32() & 0xFFFFFF).toRadixString(16).padLeft(6, '0')}.ico';
  final file = File('${where.path}${Platform.pathSeparator}$name');
  if (!file.existsSync()) await file.writeAsBytes(await renderNoticeIcon(color), flush: true);
  return file.path;
}
