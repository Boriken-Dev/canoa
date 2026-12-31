import 'dart:typed_data';

import 'package:caney/caney.dart';
import 'package:material_ui/material_ui.dart';

import '../entry.dart';

const pictureEntries = [
  GalleryEntry(
    'app_picture',
    'Pictures',
    widgets: {'AppPicture'},
    builder: appPicture,
    size: Size(640, 360),
  ),
  GalleryEntry(
    'picture_row',
    'Pictures before they are sent',
    widgets: {'PictureRow'},
    builder: pictureRow,
    size: Size(640, 200),
  ),
];

//> app_picture
Widget appPicture(BuildContext context) => Wrap(
  spacing: 16,
  runSpacing: 16,
  children: [
    // Decoded for its box and the screen's pixels, whatever its own size.
    AppPicture.bytes(
      _evening,
      width: 200,
      height: 125,
      fit: BoxFit.cover,
      label: 'An evening sky',
    ),
    // None to show: the app's own stand-in, in the same room.
    const AppPicture.address(
      null,
      width: 125,
      height: 125,
      label: 'No photo',
      empty: Icon(Icons.person, size: 48),
    ),
    // A file of a few bytes that claims 50000 by 40000 pixels: refused unread.
    AppPicture.bytes(
      _claimsTooMuch,
      width: 200,
      height: 125,
      failed: (context, failure) => Center(
        child: Text(failure.message(context), textAlign: TextAlign.center),
      ),
    ),
    // An address that is not one for a picture, with the quiet default.
    const AppPicture.address('file:///photo.png', width: 64, height: 64),
  ],
);
//<

//> picture_row
Widget pictureRow(BuildContext context) {
  // In an app: what `picturesAmong` found among the files picked, dropped or
  // pasted. `fitPicture` makes each small enough to send.
  final pictures = <NamedPicture>[
    (name: 'evening.bmp', bytes: _evening),
    (name: 'huge.bmp', bytes: _claimsTooMuch),
    (name: 'evening again.bmp', bytes: _evening),
  ];
  return StatefulBuilder(
    builder: (context, setState) => PictureRow(
      pictures: pictures,
      // A press on a thumbnail shows it large.
      onRemove: (at) => setState(() => pictures.removeAt(at)),
    ),
  );
}
//<

/// A bitmap made here, so the gallery fetches nothing.
Uint8List _bitmap(
  int width,
  int height,
  (int, int, int) Function(int x, int y) at, {
  int? claimedWidth,
  int? claimedHeight,
}) {
  final row = (width * 3 + 3) & ~3;
  final bytes = Uint8List(54 + row * height);
  final head = ByteData.sublistView(bytes)
    ..setUint16(0, 0x424d)
    ..setUint32(2, bytes.length, Endian.little)
    ..setUint32(10, 54, Endian.little)
    ..setUint32(14, 40, Endian.little)
    ..setInt32(18, claimedWidth ?? width, Endian.little)
    // Negative: the rows go down from the top.
    ..setInt32(22, -(claimedHeight ?? height), Endian.little)
    ..setUint16(26, 1, Endian.little)
    ..setUint16(28, 24, Endian.little);
  for (var y = 0; y < height; y++) {
    for (var x = 0; x < width; x++) {
      final (red, green, blue) = at(x, y);
      head
        ..setUint8(54 + y * row + x * 3, blue)
        ..setUint8(54 + y * row + x * 3 + 1, green)
        ..setUint8(54 + y * row + x * 3 + 2, red);
    }
  }
  return bytes;
}

// Kept, not made at each build: another list is another picture.
final _evening = _bitmap(320, 200, (x, y) {
  final sun = (x - 220) * (x - 220) + (y - 130) * (y - 130) < 900;
  return sun ? (255, 214, 120) : (40 + y, 60 + y ~/ 3, 150 - y ~/ 3);
});

final _claimsTooMuch = _bitmap(
  1,
  1,
  (_, _) => (0, 0, 0),
  claimedWidth: 50000,
  claimedHeight: 40000,
);
