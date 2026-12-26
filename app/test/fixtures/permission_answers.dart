// The permission card's answers as a test reaches them: Deny and Allow once on the card, every other answer a row under More choices.
import 'package:material_ui/material_ui.dart';
import 'package:flutter_test/flutter_test.dart';

final _card = find.byKey(const Key('permission-card'));
final _choices = find.byKey(const Key('permission-choices'));

/// Opens More choices, and leaves it open when it is.
Future<void> openChoices(WidgetTester tester) async {
  if (_choices.evaluate().isNotEmpty) return;
  await tester.tap(find.byKey(const Key('permission-more')));
  await tester.pump();
  await tester.pump(const Duration(milliseconds: 300));
}

/// Whether the card shows [name] as a button, outside the rows.
bool onCard(String name) =>
    find.descendant(of: _card, matching: find.text(name)).evaluate().isNotEmpty && find.descendant(of: _choices, matching: find.text(name)).evaluate().isEmpty;

/// Taps the answer called [name], opening More choices for one that is a row.
Future<void> answerWith(WidgetTester tester, String name) async {
  if (onCard(name)) {
    await tester.tap(find.descendant(of: _card, matching: find.text(name)).last);
  } else {
    await openChoices(tester);
    final row = find.descendant(of: _choices, matching: find.text(name));
    await tester.ensureVisible(row);
    await tester.tap(row);
  }
  await tester.pump();
}

String _first(Finder from) => (find.descendant(of: from, matching: find.byType(Text)).evaluate().first.widget as Text).data ?? '';

/// Every answer the card offers, in the order it shows them: Deny, the filled answer, any that stand as buttons, then the rows.
Future<List<String>> offered(WidgetTester tester) async {
  final names = <String>[
    for (final key in const ['permission-deny', 'permission-primary'])
      if (find.byKey(Key(key)).evaluate().isNotEmpty) _first(find.byKey(Key(key))),
    for (final item in find.byWidgetPredicate((w) => w.key is ValueKey<String> && (w.key as ValueKey<String>).value.startsWith('answer-')).evaluate())
      _first(find.byWidget(item.widget)),
  ];
  if (find.byKey(const Key('permission-more')).evaluate().isNotEmpty) {
    await openChoices(tester);
    for (final tile in find.descendant(of: _choices, matching: find.byType(ListTile)).evaluate()) {
      names.add(((tile.widget as ListTile).title! as Text).data ?? '');
    }
  }
  return names;
}

/// Taps the answer of [kind] by what it is, whatever the agent named it: Deny for `reject_once`, the filled Allow once for
/// `allow_once`, and a button standing by its own name for the rest.
Future<void> answerKind(WidgetTester tester, String kind) async {
  final standing = find.byKey(Key('answer-$kind'));
  final target = switch (kind) {
    'reject_once' => find.byKey(const Key('permission-deny')),
    'allow_once' => find.byKey(const Key('permission-primary')).evaluate().isNotEmpty ? find.byKey(const Key('permission-primary')) : standing,
    _ => standing,
  };
  await tester.ensureVisible(target);
  await tester.tap(target);
  await tester.pump();
}
