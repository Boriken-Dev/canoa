import 'package:caney/code.dart';
import 'package:caney/diff.dart';
import 'package:caney/markdown.dart';
import 'package:material_ui/material_ui.dart';

import '../entry.dart';

const markdownEntries = [
  GalleryEntry(
    'reader',
    'Markdown reader',
    widgets: {'MarkdownView'},
    builder: reader,
    size: Size(720, 620),
  ),
  GalleryEntry(
    'code_block',
    'Code in colours',
    widgets: {'MarkdownView'},
    builder: codeBlock,
    size: Size(720, 420),
  ),
  GalleryEntry(
    'sliver',
    'Markdown in a scroll view',
    widgets: {'SliverMarkdown'},
    builder: sliver,
    size: Size(560, 420),
  ),
  GalleryEntry(
    'differences',
    'Two texts compared',
    widgets: {'DiffView'},
    builder: differences,
    size: Size(720, 420),
  ),
  GalleryEntry(
    'differences_in_chat',
    'A diff in a chat',
    widgets: {'DiffView'},
    builder: differencesInChat,
    size: Size(560, 420),
  ),
];

//> reader
Widget reader(BuildContext context) =>
    // Nothing is fetched or opened by itself: a picture is its words, and a
    // press on a link shows the whole address first.
    MarkdownView(_guide, scrolls: true, code: codeColours());

const _guide = '''
# Field notes

Text in **bold**, in *italics*, ~~struck out~~ and `as code`, with a
[link to read more](https://example.com/notes) and a footnote.[^1]

- [x] Measure the room
- [ ] Order the shelves
  - two of oak
  - one of pine

> A quote keeps to its side.

| Shelf | Width | Holds |
| :---- | ----: | ----: |
| Top   | 80 cm | 12 kg |
| Lower | 80 cm | 25 kg |

[^1]: Taken on a dry day.
''';
//<

//> code_block
Widget codeBlock(BuildContext context) => MarkdownView(
  _program,
  scrolls: true,
  // From package:caney/code.dart; an app without it shows code plain.
  code: codeColours(),
);

const _program = '''
```dart
/// The cost of [count] shelves.
double total(int count, {double each = 18.5}) {
  if (count < 0) throw ArgumentError.value(count, 'count');
  return count * each; // no discount yet
}
```

```diff
- const width = 76;
+ const width = 80;
```
''';
//<

//> sliver
Widget sliver(BuildContext context) => CustomScrollView(
  slivers: [
    const SliverToBoxAdapter(child: Text('Above the text')),
    SliverMarkdown(
      [for (var day = 1; day <= 200; day++) '## Day $day\n\nNothing to report.']
          .join('\n\n'),
    ),
  ],
);
//<

//> differences
// From package:caney/diff.dart. It scrolls itself, so it needs a bounded height.
// Compare where the texts change, not in a build: another object is another
// difference, which opens at its top again.
final _compared = compareTexts(_shelves(12, 'oak'), _shelves(14, 'pine'));

// With onLine a line can be pressed, and marks says which carry something of the
// app's: here a press keeps a note on a line, or takes it back.
final _noted = {
  _compared.lines.firstWhere((line) => line.kind == DiffKind.added),
};

Widget differences(BuildContext context) => StatefulBuilder(
  builder: (context, setState) => DiffView(
    diff: _compared,
    path: 'shelves.dart',
    onLine: (line) => setState(() {
      if (!_noted.remove(line)) _noted.add(line);
    }),
    marks: (line) => _noted.contains(line) ? '1 note' : null,
  ),
);

String _shelves(int count, String wood) =>
    '''
/// The shelves to order.
const wood = '$wood';
const count = $count;
const width = 80;
const depth = 30;
const holds = 12;

double total({double each = 18.5}) {
  return count * each;
}
''';
//<

//> differences_in_chat
// A unified diff, as `git diff` prints it, as high as its lines: past the
// height given a button shows more.
final _read = readDiff(_patch);

Widget differencesInChat(BuildContext context) =>
    SingleChildScrollView(child: DiffView.inline(diff: _read, maxHeight: 200));

const _patch = r'''
diff --git a/lib/order.dart b/lib/order.dart
--- a/lib/order.dart
+++ b/lib/order.dart
@@ -12,7 +12,8 @@ class Order {
   final int count;
   final double each;
 
-  double get total => count * each;
+  double get total => count * each * (1 - discount);
+  double get discount => count > 10 ? .1 : 0;
 
   @override
   String toString() => '$count at $each';
''';
//<
