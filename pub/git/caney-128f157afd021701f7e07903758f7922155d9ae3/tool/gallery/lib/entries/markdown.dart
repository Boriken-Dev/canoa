import 'package:caney/code.dart';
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
