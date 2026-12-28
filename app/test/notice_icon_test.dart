// The icon of the app's notices is the brand's mark drawn in the dark look's accent, packed as the .ico Windows loads.
import 'dart:io';
import 'dart:typed_data';
import 'dart:ui' as ui;

import 'package:canoa/attention/notice_icon.dart';
import 'package:canoa/brand.dart';
import 'package:canoa/theme/look.dart' show brandColor;
import 'package:flutter/painting.dart' show Color;
import 'package:flutter_test/flutter_test.dart';

const _amber = Color(0xFF9A5B1E), _red = Color(0xFFC0392B);

Future<List<int>> _solidPixels(Uint8List png) async {
  final codec = await ui.instantiateImageCodec(png);
  final image = (await codec.getNextFrame()).image;
  final data = (await image.toByteData())!.buffer.asUint8List();
  final colours = <int>{};
  for (var at = 0; at < data.length; at += 4) {
    if (data[at + 3] == 255) colours.add((data[at] << 16) | (data[at + 1] << 8) | data[at + 2]);
  }
  image.dispose();
  return colours.toList();
}

void main() {
  TestWidgetsFlutterBinding.ensureInitialized();

  testWidgets('the mark is drawn in the colour it is given, and two colours give two pictures', (tester) async {
    await tester.runAsync(() async {
      final one = await renderMarkPng(_amber, 32);
      final other = await renderMarkPng(_red, 32);
      expect(await _solidPixels(one), [0x9A5B1E]);
      expect(await _solidPixels(other), [0xC0392B]);
      expect(one, isNot(other));
    });
  });

  testWidgets('the icon holds a PNG for each size, as an .ico', (tester) async {
    await tester.runAsync(() async {
      final ico = await renderNoticeIcon(_red);
      final header = ByteData.sublistView(ico);
      expect([header.getUint16(0, Endian.little), header.getUint16(2, Endian.little)], [0, 1]);
      expect(header.getUint16(4, Endian.little), noticeIconSizes.length);
      for (final (index, size) in noticeIconSizes.indexed) {
        final entry = 6 + 16 * index;
        expect(header.getUint8(entry), size);
        final length = header.getUint32(entry + 8, Endian.little), offset = header.getUint32(entry + 12, Endian.little);
        final png = Uint8List.sublistView(ico, offset, offset + length);
        expect(png.sublist(0, 4), [0x89, 0x50, 0x4E, 0x47]);
        expect(await _solidPixels(png), [0xC0392B], reason: 'the $size px entry');
      }
    });
  });

  testWidgets('it is written once, as the dark accent, at an absolute path in the folder given', (tester) async {
    await tester.runAsync(() async {
      final folder = await Directory.systemTemp.createTemp('notice_icon_test');
      addTearDown(() => folder.delete(recursive: true));
      final path = await writeNoticeIcon(folder: folder);
      expect(File(path).isAbsolute, isTrue);
      expect(File(path).parent.path, folder.path);
      expect(File(path).readAsBytesSync(), await renderNoticeIcon(brandColor(Brand.accentOnDarkHex)));
      expect(await writeNoticeIcon(folder: folder), path, reason: 'asking again reuses the file');
    });
  });
}
