// A picture added to a message is fitted for sending: its metadata taken out, scaled to a 2048 px long edge (8192 px for one
// pasted from the clipboard) and to the cap, named for the form it comes out in, and refused with why when it cannot be.
import 'dart:convert';
import 'dart:typed_data';
import 'dart:ui' as ui;

import 'package:caney/window_files.dart' show WindowFile;
import 'package:canoa/chat/composer.dart';
import 'package:canoa/session_store.dart';
import 'package:flutter_test/flutter_test.dart';

import 'fixtures/window_file.dart';

/// A PNG of [width] by [height]: a gradient with [noise], which makes it compress poorly the way a photograph does.
Future<Uint8List> _png(int width, int height, {int noise = 0}) async {
  final pixels = Uint8List(width * height * 4);
  var seed = 12345;
  for (var y = 0; y < height; y++) {
    for (var x = 0; x < width; x++) {
      seed = (seed * 1103515245 + 12345) & 0x7fffffff;
      final at = (y * width + x) * 4;
      pixels[at] = (x * 255 ~/ width + (seed & noise)) & 0xff;
      pixels[at + 1] = (y * 255 ~/ height + ((seed >> 8) & noise)) & 0xff;
      pixels[at + 2] = ((x + y) * 255 ~/ (width + height) + ((seed >> 16) & noise)) & 0xff;
      pixels[at + 3] = 255;
    }
  }
  final buffer = await ui.ImmutableBuffer.fromUint8List(pixels);
  final descriptor = ui.ImageDescriptor.raw(buffer, width: width, height: height, pixelFormat: ui.PixelFormat.rgba8888);
  final codec = await descriptor.instantiateCodec();
  final image = (await codec.getNextFrame()).image;
  final data = await image.toByteData(format: ui.ImageByteFormat.png);
  image.dispose();
  codec.dispose();
  descriptor.dispose();
  buffer.dispose();
  return data!.buffer.asUint8List(data.offsetInBytes, data.lengthInBytes);
}

/// [png] with a text chunk saying [said] after its header. The chunk's checksum is left at nought: it is cut out unread.
Uint8List _saying(Uint8List png, String said) {
  final data = ascii.encode('Comment\u0000$said');
  final chunk = Uint8List(data.length + 12);
  ByteData.sublistView(chunk).setUint32(0, data.length);
  chunk.setAll(4, ascii.encode('tEXt'));
  chunk.setAll(8, data);
  // The signature and the header chunk are the first 33 bytes.
  return Uint8List.fromList([...png.sublist(0, 33), ...chunk, ...png.sublist(33)]);
}

/// A 32-bit bitmap file, which is how Windows hands over a screenshot.
Uint8List _bitmap(int width, int height) {
  final pixels = width * height * 4;
  final file = ByteData(54 + pixels)
    ..setUint8(0, 0x42)
    ..setUint8(1, 0x4d)
    ..setUint32(2, 54 + pixels, Endian.little)
    ..setUint32(10, 54, Endian.little)
    ..setUint32(14, 40, Endian.little)
    ..setInt32(18, width, Endian.little)
    ..setInt32(22, height, Endian.little)
    ..setUint16(26, 1, Endian.little)
    ..setUint16(28, 32, Endian.little)
    ..setUint32(34, pixels, Endian.little);
  final bytes = file.buffer.asUint8List();
  for (var at = 57; at < bytes.length; at += 4) {
    bytes[at] = 255;
  }
  return bytes;
}

Future<(int, int)> _size(List<int> bytes) async {
  final codec = await ui.instantiateImageCodec(Uint8List.fromList(bytes));
  final image = (await codec.getNextFrame()).image;
  final size = (image.width, image.height);
  image.dispose();
  codec.dispose();
  return size;
}

/// A clipboard's picture, which has no path and no type.
final class _Pasted implements WindowFile {
  _Pasted(this.bytes);
  final Uint8List bytes;
  @override
  String get name => 'clipboard';
  @override
  String? get mimeType => null;
  @override
  int? get size => bytes.length;
  @override
  String? get path => null;
  @override
  Future<Uint8List> readAsBytes() async => bytes;
}

String _unfit(String name, Object why) => '$name: $why';

(SessionStore, ChatSession) _draft() {
  final store = SessionStore();
  return (store, store.createDraft());
}

void main() {
  testWidgets('a picture over the cap or over 2048 px is scaled to a 2048 px edge', (tester) async {
    await tester.runAsync(() async {
      final (store, session) = _draft();
      final big = await _png(3840, 2160, noise: 0x1f);
      expect(big.length, greaterThan(maxAttachedImage));
      expect(await store.addAttachmentFitted(session, 'screen.png', big, unfit: _unfit), isNull);
      expect(await store.addAttachmentFitted(session, 'wide.png', await _png(3000, 100), unfit: _unfit), isNull);
      final [first, second] = session.attachments;
      expect((first.name, first.mimeType), ('screen.png', 'image/png'));
      expect(first.bytes!.length, lessThanOrEqualTo(maxAttachedImage));
      expect((await _size(first.bytes!)).$1, lessThanOrEqualTo(2048));
      expect((await _size(second.bytes!)).$1, 2048);
    });
  });

  testWidgets('a picture that fits keeps its size and loses what it said about itself', (tester) async {
    await tester.runAsync(() async {
      final (store, session) = _draft();
      final photo = _saying(await _png(64, 48), 'taken at home');
      expect(latin1.decode(photo), contains('taken at home'));
      expect(await store.addAttachmentFitted(session, 'photo.png', photo, unfit: _unfit), isNull);
      final attached = session.attachments.single.bytes!;
      expect(latin1.decode(attached), isNot(contains('taken at home')));
      expect(await _size(attached), (64, 48));
    });
  });

  testWidgets('the name ends as the form does, and what is no picture is refused with why', (tester) async {
    await tester.runAsync(() async {
      final (store, session) = _draft();
      expect(await store.addAttachmentFitted(session, 'scan.jpg', await _png(8, 8), unfit: _unfit), isNull);
      expect((session.attachments.single.name, session.attachments.single.mimeType), ('scan.png', 'image/png'));
      expect(await store.addAttachmentFitted(session, 'broken.png', List.filled(64, 7), unfit: _unfit), 'broken.png: PictureUnfit.notAPicture');
      expect(session.attachments, hasLength(1));
    });
  });

  testWidgets('a pasted screenshot bitmap keeps its size past 2048 px, as a PNG under the next free name', (tester) async {
    await tester.runAsync(() async {
      final (store, session) = _draft();
      final bitmap = _bitmap(3000, 2000);
      expect(bitmap.length, greaterThan(20 * 1024 * 1024), reason: 'more than a picture file is opened at');
      final box = SessionAttachments(store, session, const ComposerKit(), unfit: _unfit);
      expect(await box.addGiven([_Pasted(bitmap), _Pasted(await _png(4, 4))], desktop: true), isEmpty);
      expect([for (final each in session.attachments) each.name], ['Pasted image 1.png', 'Pasted image 2.png']);
      final first = session.attachments.first;
      expect(first.mimeType, 'image/png');
      expect(first.bytes!.length, lessThanOrEqualTo(maxAttachedImage));
      expect(await _size(first.bytes!), (3000, 2000));
    });
  });

  testWidgets('a picture added by its path is fitted too, and keeps the path', (tester) async {
    await tester.runAsync(() async {
      final (store, session) = _draft();
      final photo = _saying(await _png(64, 48), 'taken at home');
      final kit = ComposerKit(statFile: (path) async => photo.length);
      final problems = await addPaths(store, session, ['/w/photo.png'], kit, unfit: _unfit, read: (path) async => photo);
      expect(problems, isEmpty);
      final attached = session.attachments.single;
      expect(attached.path, '/w/photo.png');
      expect(latin1.decode(attached.bytes!), isNot(contains('taken at home')));
    });
  });

  testWidgets('text in a file of the workspace or a picked file goes as before', (tester) async {
    await tester.runAsync(() async {
      final (store, session) = _draft();
      final box = SessionAttachments(store, session, const ComposerKit(), unfit: _unfit);
      expect(await box.addFiles([pickedFile(TextWindowFile('notes.txt', 'hello'))]), isEmpty);
      expect(session.attachments.single.text, 'hello');
    });
  });
}
