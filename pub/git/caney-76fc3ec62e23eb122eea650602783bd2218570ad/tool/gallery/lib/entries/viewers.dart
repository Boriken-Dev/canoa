import 'dart:convert';
import 'dart:typed_data';

import 'package:caney/caney.dart';
import 'package:caney/viewers.dart';
import 'package:material_ui/material_ui.dart';

import '../entry.dart';

const viewerEntries = [
  GalleryEntry(
    'file_markdown',
    'A Markdown file',
    widgets: {'FileView'},
    builder: fileMarkdown,
    size: Size(720, 520),
    padded: false,
  ),
  GalleryEntry(
    'file_code',
    'A file of code',
    widgets: {'FileView'},
    builder: fileCode,
    size: Size(720, 420),
    padded: false,
  ),
  GalleryEntry(
    'file_log',
    'A log read in part',
    widgets: {'FileView'},
    builder: fileLog,
    size: Size(720, 420),
    padded: false,
  ),
  GalleryEntry(
    'file_diff',
    'A diff file',
    widgets: {'FileView'},
    builder: fileDiff,
    size: Size(720, 420),
    padded: false,
  ),
  GalleryEntry(
    'file_tree',
    'A JSON as a tree',
    widgets: {'FileView'},
    builder: fileTree,
    size: Size(720, 460),
    padded: false,
  ),
  GalleryEntry(
    'file_table',
    'A CSV as a table',
    widgets: {'FileView'},
    builder: fileTable,
    size: Size(720, 420),
    padded: false,
  ),
  GalleryEntry(
    'file_picture',
    'A picture file',
    widgets: {'FileView'},
    builder: filePicture,
    size: Size(720, 460),
    padded: false,
  ),
  GalleryEntry(
    'file_other',
    'A file nothing shows',
    widgets: {'FileView'},
    builder: fileOther,
    size: Size(560, 360),
    padded: false,
  ),
  GalleryEntry(
    'file_own_kind',
    'A kind of the app\'s own',
    widgets: {'FileView'},
    builder: fileOwnKind,
    size: Size(560, 360),
    padded: false,
  ),
  GalleryEntry(
    'find_list',
    'Finding in a list',
    widgets: {'FindBar', 'FindMarked'},
    builder: findList,
    size: Size(560, 360),
    padded: false,
  ),
];

//> file_markdown
// From package:caney/viewers.dart. It scrolls itself, so it needs a bounded
// height. The name and the text are what the app read: nothing is opened.
Widget fileMarkdown(BuildContext context) =>
    const FileView(name: 'notes/field.md', text: _notes);

const _notes = '''
# Field notes

Text in **bold** and `as code`.

## Shelves

| Shelf | Width | Holds |
| :---- | ----: | ----: |
| Top   | 80 cm | 12 kg |
| Lower | 80 cm | 25 kg |

```dart
double total(int count) => count * 18.5;
```

## Still to do

- [x] Measure the room
- [ ] Order the shelves
''';
//<

//> file_code
// A line to open at is marked and brought to the middle.
Widget fileCode(BuildContext context) =>
    const FileView(name: 'lib/order.dart', text: _code, line: 6);

const _code = r'''
/// An order of shelves.
class Order {
  const Order(this.count, this.each);

  final int count;
  final double each; // before the discount, which is taken from orders above ten

  double get total => count * each * (1 - discount);
  double get discount => count > 10 ? .1 : 0;

  @override
  String toString() => '$count at $each';
}
''';
//<

//> file_log
// The app read the end of a large file: the whole size says so, and `onRest`
// offers the rest. `follow` stays at the end of a text that grows.
Widget fileLog(BuildContext context) => FileView(
  name: 'night.log',
  text: [
    for (var i = 0; i < 60; i++)
      '19:${'${i % 60}'.padLeft(2, '0')}:11  frame $i written, 32 MB',
  ].join('\n'),
  size: 4 * 1024 * 1024,
  follow: true,
  onRest: () {},
);
//<

//> file_diff
Widget fileDiff(BuildContext context) =>
    const FileView(name: 'order.patch', text: _change);

const _change = r'''
diff --git a/lib/order.dart b/lib/order.dart
--- a/lib/order.dart
+++ b/lib/order.dart
@@ -5,4 +5,5 @@ class Order {
   final int count;
   final double each;

-  double get total => count * each;
+  double get total => count * each * (1 - discount);
+  double get discount => count > 10 ? .1 : 0;
''';
//<

//> file_tree
Widget fileTree(BuildContext context) =>
    const FileView(name: 'observatory.json', text: _facts);

const _facts = '''
{
  "site": "North ridge",
  "open": true,
  "altitude": 2396,
  "targets": ["M 31", "M 42", "NGC 7000"],
  "camera": {"cooled": true, "celsius": -20, "filter": null}
}
''';
//<

//> file_table
Widget fileTable(BuildContext context) => const FileView(
  name: 'frames.csv',
  text: '''
target,filter,exposure,frames,note
M 31,luminance,120,40,"Clear, no moon"
M 42,hydrogen alpha,60,24,Clouds after midnight
NGC 7000,hydrogen alpha,300,14,"Guiding on HD 199629, then lost it"
IC 1396,oxygen III,300,0,
''',
);
//<

//> file_picture
// Bytes the app has: fitted, at its size, zoomed and moved.
Widget filePicture(BuildContext context) =>
    FileView(name: 'evening.bmp', bytes: _evening);
//<

//> file_other
// What nothing shows is what is known of it, with the app's own actions.
Widget fileOther(BuildContext context) => FileView(
  name: 'report.pdf',
  bytes: utf8.encode('%PDF-1.7\n'),
  size: 184320,
  actions: [
    ShellMenuItem(label: 'Open', icon: Icons.open_in_new, onPressed: () {}),
    ShellMenuItem(label: 'Save', icon: Icons.download, onPressed: () {}),
  ],
);
//<

//> file_own_kind
// A list given to the view: tried before caney's kinds, the source still in
// the switch.
Widget fileOwnKind(BuildContext context) => FileView(
  name: 'cast.scene',
  text: 'Ana\nBelisario\nCoral',
  kinds: [
    FileKind(
      id: 'cast',
      label: (context) => 'Cast',
      shows: (file) => file.extension == 'scene',
      build: (context, file, viewing) => ListView(
        children: [
          for (final name in file.text!.split('\n'))
            ListTile(leading: const Icon(Icons.person), title: Text(name)),
        ],
      ),
    ),
  ],
);
//<

//> find_list
// An app's own list: it says what each row reads and how to show one, the bar
// searches, and each row marks what matched.
const _rows = [
  'Dome opened',
  'Filter set to hydrogen alpha',
  'Guiding on HD 199629',
  'Frame 14 written',
  'Cloud: guiding lost',
  'Guiding again',
];

Widget findList(BuildContext context) => Held(
  () => ListFind(
    length: () => _rows.length,
    text: (row) => _rows[row],
    // Six rows are all in view; a long list scrolls to the row here.
    reveal: (row, nth) {},
  )..search(const FindQuery('guiding')),
  builder: (context, search, _) => Column(
    children: [
      FindBar(find: search, autofocus: false),
      Expanded(
        child: ListenableBuilder(
          listenable: search,
          builder: (context, _) => ListView(
            padding: const EdgeInsets.all(12),
            children: [
              for (final (i, row) in _rows.indexed)
                FindMarked(
                  query: search.query,
                  current: search.currentIn(i),
                  reveal: search.shows,
                  child: Text(row),
                ),
            ],
          ),
        ),
      ),
    ],
  ),
);
//<

/// A bitmap made here, so the gallery fetches nothing.
Uint8List _bitmap(int width, int height) {
  final row = (width * 3 + 3) & ~3;
  final bytes = Uint8List(54 + row * height);
  final head = ByteData.sublistView(bytes)
    ..setUint16(0, 0x424d)
    ..setUint32(2, bytes.length, Endian.little)
    ..setUint32(10, 54, Endian.little)
    ..setUint32(14, 40, Endian.little)
    ..setInt32(18, width, Endian.little)
    // Negative: the rows go down from the top.
    ..setInt32(22, -height, Endian.little)
    ..setUint16(26, 1, Endian.little)
    ..setUint16(28, 24, Endian.little);
  for (var y = 0; y < height; y++) {
    for (var x = 0; x < width; x++) {
      final sun = (x - 220) * (x - 220) + (y - 130) * (y - 130) < 900;
      final at = 54 + y * row + x * 3;
      head
        ..setUint8(at, sun ? 120 : 150 - y ~/ 3)
        ..setUint8(at + 1, sun ? 214 : 60 + y ~/ 3)
        ..setUint8(at + 2, sun ? 255 : 40 + y);
    }
  }
  return bytes;
}

// Kept, not made at each build: another list is another file.
final _evening = _bitmap(320, 200);
