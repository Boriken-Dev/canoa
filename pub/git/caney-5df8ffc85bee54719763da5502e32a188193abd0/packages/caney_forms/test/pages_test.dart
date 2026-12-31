// `widget: pages`: a list, a map or a group of a form on pages of its own.

import 'package:caney/testing.dart';
import 'package:caney_forms/caney_forms.dart';
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';

import 'support.dart';

const source = {
  'type': 'object',
  'required': ['id'],
  'properties': {
    'id': {'type': 'string', 'title': 'Id'},
    'provider': {
      'type': 'string',
      'title': 'Provider',
      'enum': ['dvb', 'iptv'],
      'x-enum-labels': {'dvb': 'Aerial', 'iptv': 'Network'},
    },
    'host': {'type': 'string', 'title': 'Host'},
    'token': {'type': 'string', 'title': 'Token', 'x-sensitive': true},
    'recorders': {
      'type': 'array',
      'title': 'Recorders',
      'items': {
        'type': 'object',
        'properties': {
          'name': {'type': 'string', 'title': 'Recorder name'},
        },
      },
    },
  },
};

const schema = {
  'type': 'object',
  'properties': {
    'name': {'type': 'string', 'title': 'Name'},
    'sources': {
      'type': 'array',
      'title': 'Sources',
      'description': 'Where channels come from.',
      'items': source,
    },
    'tls': {
      'type': 'object',
      'title': 'TLS',
      'properties': {
        'ca': {'type': 'string', 'title': 'Authority'},
      },
    },
    'profiles': {
      'type': 'object',
      'title': 'Profiles',
      'additionalProperties': {
        'type': 'object',
        'properties': {
          'rate': {'type': 'integer', 'title': 'Rate'},
        },
      },
    },
    'tags': {
      'type': 'array',
      'title': 'Tags',
      'items': {'type': 'string'},
    },
  },
};

const hints = {
  'fields': {
    'sources': {
      'widget': 'pages',
      'rowTitle': 'id',
      'rowDetail': 'provider',
      'form': {
        'fields': {
          'token': {'widget': 'password'},
          'recorders': {'widget': 'pages', 'rowTitle': 'name'},
        },
      },
    },
    'tls': {'widget': 'pages'},
    'profiles': {'widget': 'pages'},
    'tags': {'widget': 'pages'},
  },
};

Map<String, Object?> filled() => {
  'name': 'home',
  'sources': [
    {'id': 'satellite', 'provider': 'dvb', 'host': 'a', 'token': 'xyzzy'},
    {'id': 'cable', 'provider': 'iptv', 'host': 'b'},
  ],
};

FormModel draft([Map<String, Object?>? value]) =>
    draftOf(schema, form: hints, value: value ?? filled());

/// An app's name for a choice, looked up by the path without positions.
class _AppWords extends FormWords {
  const _AppWords();

  @override
  ChoiceText? choiceOf(
    String path,
    String fieldPath,
    FieldSchema field,
    Object? value,
  ) => fieldPath == 'groups.limits' && value == 'cpu'
      ? const ChoiceText(label: 'Processor')
      : null;
}

Finder field(String path) => find.byKey(Key('form-field-$path'));
Finder row(String path) => find.byKey(Key('form-page-$path'));
final head = find.byKey(const Key('form-page-head'));

Future<void> press(WidgetTester tester, Finder at) async {
  await tester.ensureVisible(at);
  await tester.tap(at);
  await tester.pumpAndSettle();
}

Future<void> key(WidgetTester tester, LogicalKeyboardKey which) async {
  await tester.sendKeyEvent(which);
  await tester.pumpAndSettle();
}

/// The form on a pushed page that fills it.
Future<void> page(
  WidgetTester tester,
  FormModel model, {
  FormSave? onSave,
  bool tv = false,
  String language = 'en',
  Map<String, String> problems = const {},
}) => pushPage(
  tester,
  (_) => CaneyForm(
    model: model,
    fills: true,
    onSave: onSave ?? (_) => <String, String>{},
    problems: problems,
  ),
  tv: tv,
  language: language,
);

/// The form in its dialog, opened from a page.
Future<void> dialog(
  WidgetTester tester,
  FormModel model, {
  FormSave? onSave,
}) async {
  await pushPage(
    tester,
    (context) => TextButton(
      onPressed: () => showCaneyFormDialog(
        context,
        title: 'Server',
        builder: (_) => CaneyForm(
          model: model,
          onSave: onSave ?? (_) => <String, String>{},
        ),
      ),
      child: const Text('Open'),
    ),
  );
  await press(tester, find.text('Open'));
}

void main() {
  testWidgets('a list, a map and a group are one row each', (tester) async {
    await page(tester, draft());

    expect(row('sources'), findsOneWidget);
    expect(find.text('2 entries'), findsOneWidget);
    expect(find.text('Where channels come from.'), findsOneWidget);
    expect(row('tls'), findsOneWidget);
    expect(row('profiles'), findsOneWidget);
    expect(row('tags'), findsOneWidget);
    expect(field('sources[0].id'), findsNothing);
    expect(field('tls.ca'), findsNothing);
    expect(field('name'), findsOneWidget);
    expect(head, findsNothing);
  });

  testWidgets('the pages go down and Back comes up with what was typed, '
      'under one Save', (tester) async {
    final model = draft();
    Map<String, Object?>? saved;
    await page(
      tester,
      model,
      onSave: (draft) {
        saved = draft.value();
        return {};
      },
    );

    await press(tester, row('sources'));
    expect(field('name'), findsNothing);
    expect(row('sources[0]'), findsOneWidget);
    expect(find.text('satellite'), findsOneWidget);
    expect(find.text('Aerial'), findsOneWidget);
    expect(
      find.descendant(of: head, matching: find.text('Sources')),
      findsOneWidget,
    );
    expect(find.text('Save'), findsOneWidget);

    await press(tester, row('sources[1]'));
    expect(field('sources[1].host'), findsOneWidget);
    expect(field('sources[0].host'), findsNothing);
    expect(row('sources[1].recorders'), findsOneWidget);
    expect(
      find.descendant(of: head, matching: find.text('Sources')),
      findsOneWidget,
    );
    expect(
      find.descendant(of: head, matching: find.text('cable')),
      findsOneWidget,
    );
    await tester.enterText(field('sources[1].host'), 'there');

    await back(tester);
    expect(row('sources[1]'), findsOneWidget);
    expect(asking, isFalse);
    await press(tester, row('sources[1]'));
    expect(find.text('there'), findsOneWidget);

    await press(tester, find.byTooltip('Back'));
    await press(tester, find.byTooltip('Back'));
    expect(field('name'), findsOneWidget);
    await press(tester, find.text('Save'));
    expect((saved!['sources']! as List)[1], containsPair('host', 'there'));
  });

  testWidgets('a row never shows a secret, and an entry without its name is '
      'called by its number', (tester) async {
    final model = draftOf(
      schema,
      form: {
        'fields': {
          'sources': {
            'widget': 'pages',
            'rowTitle': 'token',
            'rowDetail': 'token',
          },
        },
      },
      value: filled(),
    );
    await page(tester, model);
    await press(tester, row('sources'));

    expect(find.text('xyzzy'), findsNothing);
    expect(find.text('Sources 1'), findsOneWidget);
  });

  testWidgets('a row is named and described by several members at once', (
    tester,
  ) async {
    final model = draftOf(
      schema,
      form: {
        'fields': {
          'sources': {
            'widget': 'pages',
            'rowTitle': ['host', 'token', 'id'],
            'rowDetail': ['provider', 'token', 'host'],
          },
        },
      },
      value: {
        'sources': [
          {'id': 'satellite', 'provider': 'dvb', 'host': 'a', 'token': 'xyzzy'},
          {'host': '', 'provider': 'iptv'},
          {'token': 'xyzzy'},
        ],
      },
    );
    await page(tester, model);
    await press(tester, row('sources'));

    // Each that says something, in the order given; never a secret.
    expect(find.text('a, satellite'), findsOneWidget);
    expect(find.text('Aerial, a'), findsOneWidget);
    expect(find.text('Sources 2'), findsOneWidget);
    expect(find.text('Network'), findsOneWidget);
    expect(find.text('Sources 3'), findsOneWidget);
    expect(find.textContaining('xyzzy'), findsNothing);
    await press(tester, row('sources[0]'));
    expect(
      find.descendant(of: head, matching: find.text('a, satellite')),
      findsOneWidget,
    );
  });

  testWidgets('an entry of variants has a page, and its row says its choice', (
    tester,
  ) async {
    Map<String, Object?> arm(
      String kind,
      String title,
      Map<String, Object?> fields,
    ) => {
      'type': 'object',
      'title': title,
      'required': ['kind'],
      'properties': {
        'kind': {'const': kind},
        ...fields,
      },
    };
    final model = draftOf(
      {
        'type': 'object',
        'properties': {
          'steps': {
            'type': 'array',
            'title': 'Steps',
            'items': {
              'x-variant-tag': 'kind',
              'oneOf': [
                arm('run', 'Run a program', {
                  'command': {'type': 'string', 'title': 'Command'},
                }),
                arm('call', 'Call an address', {
                  'address': {'type': 'string', 'title': 'Address'},
                  'token': {
                    'type': 'string',
                    'title': 'Token',
                    'x-sensitive': true,
                  },
                }),
              ],
            },
          },
        },
      },
      form: {
        'fields': {
          'steps': {
            'widget': 'pages',
            'rowTitle': ['command', 'address', 'token'],
            'rowDetail': 'kind',
          },
        },
      },
      value: {
        'steps': [
          {'kind': 'run', 'command': 'make'},
          {'kind': 'call', 'address': 'here', 'token': 'xyzzy'},
        ],
      },
    );
    await page(tester, model);
    await press(tester, row('steps'));
    expect(find.text('make'), findsOneWidget);
    expect(find.text('Run a program'), findsOneWidget);
    expect(find.text('here'), findsOneWidget);
    expect(find.text('Call an address'), findsOneWidget);
    expect(find.textContaining('xyzzy'), findsNothing);

    await press(tester, row('steps[0]'));
    expect(
      find.descendant(of: head, matching: find.text('make')),
      findsOneWidget,
    );
    await tester.enterText(field('steps[0].command'), 'make all');
    await tester.pumpAndSettle();
    expect((model.value()['steps']! as List).first, {
      'kind': 'run',
      'command': 'make all',
    });

    await press(tester, find.byTooltip('Back'));
    expect(find.text('make all'), findsOneWidget);
    // A new entry opens its page, where its kind is chosen.
    await press(tester, find.byKey(const Key('form-add-steps')));
    expect(
      find.descendant(of: head, matching: find.text('Steps 3')),
      findsOneWidget,
    );
    await press(tester, field('steps[2]'));
    await press(tester, find.text('Call an address').last);
    expect(field('steps[2].address'), findsOneWidget);
  });

  testWidgets('the question before leaving comes at the form alone', (
    tester,
  ) async {
    await page(tester, draft());
    await press(tester, row('tls'));
    await tester.enterText(field('tls.ca'), 'ours');

    await back(tester);
    expect(asking, isFalse);
    expect(row('tls'), findsOneWidget);
    await back(tester);
    expect(asking, isTrue);
    await answer(tester, 'Keep editing');
    expect(row('tls'), findsOneWidget);
  });

  testWidgets('adding opens the new entry, of a list and of a map', (
    tester,
  ) async {
    final model = draft();
    await page(tester, model);
    await press(tester, row('sources'));
    await press(tester, find.byKey(const Key('form-add-sources')));

    expect(model.lengthOf('sources'), 3);
    expect(field('sources[2].id'), findsOneWidget);
    await back(tester);
    expect(row('sources[2]'), findsOneWidget);
    await back(tester);

    await press(tester, row('profiles'));
    await tester.enterText(find.byKey(const Key('form-add-profiles')), 'low');
    await tester.testTextInput.receiveAction(TextInputAction.done);
    await tester.pumpAndSettle();
    expect(field('profiles[low].rate'), findsOneWidget);
    expect(
      find.descendant(of: head, matching: find.text('low')),
      findsOneWidget,
    );
  });

  testWidgets('an entry moves and goes from its row', (tester) async {
    final model = draft();
    await page(tester, model);
    await press(tester, row('sources'));

    await press(tester, find.byTooltip('Move satellite down'));
    expect(model.read('sources[0].id'), 'cable');
    await press(tester, find.byTooltip('Remove satellite'));
    expect(model.lengthOf('sources'), 1);
    expect(row('sources[0]'), findsOneWidget);
    expect(row('sources[1]'), findsNothing);
  });

  testWidgets(
    'on a phone a row keeps its width, and what it can do is a menu',
    (tester) async {
      tester.view.devicePixelRatio = 1;
      tester.view.physicalSize = const Size(360, 760);
      addTearDown(tester.view.reset);
      final model = draft();
      await page(tester, model);
      await press(tester, row('sources'));
      expect(find.byKey(const Key('form-remove-sources-0')), findsNothing);
      await press(tester, find.byTooltip('Actions for satellite'));
      await press(tester, find.text('Move down'));
      expect(model.read('sources[0].id'), 'cable');
      await press(tester, find.byTooltip('Actions for satellite'));
      await press(tester, find.text('Remove'));
      expect(model.lengthOf('sources'), 1);
      // One thing to do is its own button.
      expect(find.byKey(const Key('form-remove-sources-0')), findsOneWidget);
    },
  );

  testWidgets('a page whose entry goes is left', (tester) async {
    final model = draft();
    await page(tester, model);
    await press(tester, row('sources'));
    await press(tester, row('sources[1]'));

    model.removeFromList('sources', 1);
    await tester.pumpAndSettle();
    expect(field('sources[1].host'), findsNothing);
    expect(row('sources[0]'), findsOneWidget);
  });

  testWidgets('a refusal opens the pages on the way to its field', (
    tester,
  ) async {
    await page(
      tester,
      draft(),
      onSave: (_) => {'sources[1].host': 'Nobody answers there.'},
    );
    await press(tester, find.text('Save'));

    expect(field('sources[1].host'), findsOneWidget);
    expect(find.text('Nobody answers there.'), findsOneWidget);
    expect(focusIn(field('sources[1].host')), isTrue);

    // The way back is marked.
    await back(tester);
    expect(
      find.descendant(
        of: row('sources[1]'),
        matching: find.bySemanticsLabel(RegExp('Has a problem')),
      ),
      findsOneWidget,
    );
    expect(
      find.descendant(
        of: row('sources[0]'),
        matching: find.byIcon(Icons.error_outline),
      ),
      findsNothing,
    );
    await back(tester);
    expect(
      find.descendant(
        of: row('sources'),
        matching: find.byIcon(Icons.error_outline),
      ),
      findsOneWidget,
    );
  });

  for (final inDialog in [false, true]) {
    testWidgets(
      'a whole-form refusal stays on the open ${inDialog ? 'dialog page' : 'page'}',
      (tester) async {
        final semantics = tester.ensureSemantics();
        final model = draft({
          'sources': [
            {
              'id': 'satellite',
              'recorders': [
                {'name': 'Library'},
              ],
            },
          ],
        });
        const message = 'Settings could not be saved';
        Map<String, String> refuse(FormModel _) => {'': message};
        if (inDialog) {
          await dialog(tester, model, onSave: refuse);
        } else {
          await page(tester, model, onSave: refuse);
        }
        await press(tester, row('sources'));
        await press(tester, row('sources[0]'));
        await press(tester, row('sources[0].recorders'));
        await press(tester, row('sources[0].recorders[0]'));
        final recorder = field('sources[0].recorders[0].name');
        await press(tester, find.text('Save'));

        final banner = find.text(message);
        expect(recorder, findsOneWidget);
        expect(field('name'), findsNothing);
        expect(banner.hitTestable(), findsOneWidget);
        expect(
          tester.getBottomLeft(banner).dy,
          lessThan(tester.getTopLeft(recorder).dy),
        );
        expect(
          tester.getSemantics(banner),
          isSemantics(label: message, isLiveRegion: true),
        );

        await back(tester);
        expect(row('sources[0].recorders[0]'), findsOneWidget);
        expect(banner, findsOneWidget);
        await press(tester, row('sources[0].recorders[0]'));
        await tester.enterText(recorder, 'Archive');
        await tester.pumpAndSettle();
        expect(banner, findsNothing);
        semantics.dispose();
      },
    );
  }

  testWidgets('by a remote a whole-form refusal leaves the focus on Save', (
    tester,
  ) async {
    final model = draft();
    await page(
      tester,
      model,
      onSave: (_) => {'': 'The server is offline.'},
      tv: true,
    );
    await press(tester, row('sources'));
    await press(tester, row('sources[0]'));
    final save = find.widgetWithText(FilledButton, 'Save');
    // After a touch the first key of a remote only marks the focus.
    await key(tester, LogicalKeyboardKey.arrowDown);
    Focus.of(tester.element(find.text('Save'))).requestFocus();
    await tester.pumpAndSettle();
    expect(focusIn(save), isTrue);
    await key(tester, LogicalKeyboardKey.select);

    expect(field('sources[0].id'), findsOneWidget);
    expect(find.text('The server is offline.').hitTestable(), findsOneWidget);
    expect(focusIn(save), isTrue);
    expect(tester.testTextInput.isVisible, isFalse);
  });

  testWidgets('what the check refuses deep inside is gone to', (tester) async {
    final model = draft({
      'sources': [
        {'id': 'satellite', 'recorders': <Object?>[]},
        {'provider': 'iptv'},
      ],
    });
    await page(tester, model);
    await press(tester, row('tls'));
    await press(tester, find.text('Save'));

    expect(field('sources[1].id'), findsOneWidget);
    expect(focusIn(field('sources[1].id')), isTrue);
  });

  testWidgets('by keyboard each page has the focus, and Back gives it to the '
      'row', (tester) async {
    await page(tester, draft());
    // To the row by Tab alone.
    for (var i = 0; i < 20 && !focusIn(row('sources')); i++) {
      await key(tester, LogicalKeyboardKey.tab);
    }
    await key(tester, LogicalKeyboardKey.enter);
    expect(focusIn(row('sources[0]')), isTrue);
    await key(tester, LogicalKeyboardKey.enter);
    expect(focusIn(field('sources[0].id')), isTrue);
    await key(tester, LogicalKeyboardKey.escape);
    expect(focusIn(row('sources[0]')), isTrue);
    await key(tester, LogicalKeyboardKey.escape);
    expect(focusIn(row('sources')), isTrue);
  });

  testWidgets('by arrows and OK alone', (tester) async {
    await page(tester, draft(), tv: true);
    await tester.pumpAndSettle();
    for (var i = 0; i < 8 && !focusIn(row('sources')); i++) {
      await key(tester, LogicalKeyboardKey.arrowDown);
    }
    await key(tester, LogicalKeyboardKey.select);
    expect(focusIn(row('sources[0]')), isTrue);
    await key(tester, LogicalKeyboardKey.arrowDown);
    expect(focusIn(row('sources[1]')), isTrue);
    await key(tester, LogicalKeyboardKey.select);
    expect(focusIn(field('sources[1].id')), isTrue);
    // At rest: no keyboard until OK.
    expect(tester.testTextInput.isVisible, isFalse);
    await back(tester);
    expect(focusIn(row('sources[1]')), isTrue);
    await back(tester);
    expect(focusIn(row('sources')), isTrue);
  });

  testWidgets('a remote starts inside a page when Save had focus before', (
    tester,
  ) async {
    final model = draftOf({
      ...schema,
      'properties': {
        ...schema['properties'] as Map<String, Object?>,
        'tls': {
          'type': 'object',
          'title': 'TLS',
          'properties': {
            'ca': {'type': 'string', 'title': 'Authority'},
            'key': {'type': 'string', 'title': 'Key'},
          },
        },
      },
    }, form: hints);
    await pushPage(
      tester,
      (_) => CaneyForm(
        model: model,
        fills: true,
        onSave: (_) => null,
        unavailable: const {'tls.ca': 'Managed elsewhere', 'tags': 'Locked'},
      ),
      tv: true,
    );
    await key(tester, LogicalKeyboardKey.arrowDown);
    final save = find.widgetWithText(FilledButton, 'Save');
    Focus.of(tester.element(find.text('Save'))).requestFocus();
    await tester.pumpAndSettle();
    expect(focusIn(save), isTrue);
    Future<void> open(String title) async {
      Focus.of(tester.element(find.text(title))).requestFocus();
      await tester.pumpAndSettle();
      await key(tester, LogicalKeyboardKey.select);
    }

    await open('Sources');
    final addSources = find.byKey(const Key('form-add-sources'));
    expect(addSources, findsOneWidget);
    expect(
      focusIn(addSources),
      isTrue,
      reason: '${FocusManager.instance.primaryFocus}',
    );
    await back(tester);
    await open('TLS');
    expect(focusIn(field('tls.key')), isTrue);
    expect(tester.testTextInput.isVisible, isFalse);
    await back(tester);
    await open('Profiles');
    expect(focusIn(find.byKey(const Key('form-add-profiles'))), isTrue);
    expect(tester.testTextInput.isVisible, isFalse);
    await back(tester);
    await open('Tags');
    expect(focusIn(save) || focusIn(head), isTrue);
  });

  testWidgets('in a dialog the pages turn inside it', (tester) async {
    final model = draft();
    var saves = 0;
    await dialog(
      tester,
      model,
      onSave: (_) {
        saves++;
        return {};
      },
    );
    expect(find.text('Server'), findsOneWidget);
    await press(tester, row('sources'));
    await press(tester, row('sources[0]'));

    expect(find.byType(Dialog), findsNothing);
    expect(find.text('Sources › satellite'), findsOneWidget);
    expect(field('sources[0].host'), findsOneWidget);
    // Enter is the field's on a page: the form stays.
    await tester.enterText(field('sources[0].host'), 'there');
    await tester.testTextInput.receiveAction(TextInputAction.done);
    await tester.pumpAndSettle();
    expect(saves, 0);

    await back(tester);
    expect(find.text('Sources'), findsOneWidget);
    expect(row('sources[0]'), findsOneWidget);
    await key(tester, LogicalKeyboardKey.escape);
    expect(find.text('Server'), findsOneWidget);
    expect(asking, isFalse);
    await back(tester);
    expect(asking, isTrue);
    await answer(tester, 'Keep editing');

    await press(tester, row('tls'));
    await press(tester, find.widgetWithText(TextButton, 'Back'));
    expect(row('tls'), findsOneWidget);
    await press(tester, row('tls'));
    await press(tester, find.text('Save'));
    expect(saves, 1);
    expect(find.text('Server'), findsNothing);
  });

  testWidgets('a refusal two lists down, an entry missing or a whole list', (
    tester,
  ) async {
    final model = draft({
      'sources': [
        {
          'id': 'satellite',
          'recorders': [
            {'name': 'one'},
          ],
        },
      ],
    });
    var refused = {'sources[0].recorders[0].name': 'Taken.'};
    await dialog(tester, model, onSave: (_) => refused);
    await press(tester, find.text('Save'));
    expect(find.text('Sources › satellite › Recorders › one'), findsOneWidget);
    expect(focusIn(field('sources[0].recorders[0].name')), isTrue);

    // Said of a whole list: at its row.
    refused = {'sources': 'One more is needed.'};
    await press(tester, find.text('Save'));
    expect(find.text('Server'), findsOneWidget);
    expect(find.text('One more is needed.'), findsOneWidget);
    expect(focusIn(row('sources')), isTrue);

    // An entry that is not there: said on its list's page, as far as the way
    // goes.
    await press(tester, row('tls'));
    refused = {'sources[7].host': 'Gone.'};
    await press(tester, find.text('Save'));
    expect(find.text('Sources'), findsOneWidget);
    expect(find.textContaining('Gone.'), findsOneWidget);

    // What no field has a name for is said at the top of the first.
    refused = {'nowhere': 'Lost.'};
    await press(tester, find.text('Save'));
    expect(find.text('Server'), findsOneWidget);
    expect(find.textContaining('Lost.'), findsOneWidget);
  });

  testWidgets('by arrows a refusal is gone to, and a list page is walked', (
    tester,
  ) async {
    await page(
      tester,
      draft(),
      tv: true,
      onSave: (_) => {'sources[1].host': 'Nobody answers there.'},
    );
    await press(tester, find.text('Save'));
    expect(focusIn(field('sources[1].host')), isTrue);

    await back(tester);
    final walk = await walkWithArrows((key) async {
      await tester.sendKeyEvent(key);
      await tester.pumpAndSettle();
    });
    expect(walk.missed, isEmpty);
    expect(walk.lost, isEmpty);
    expect(walk.traps, isEmpty);
  });

  testWidgets('an add box that refuses is gone to on its page', (tester) async {
    final model = draft({
      'profiles': {
        'low': {'rate': 1},
      },
    });
    await page(tester, model);
    await press(tester, row('profiles'));
    await tester.enterText(find.byKey(const Key('form-add-profiles')), 'low');
    await back(tester);
    expect(row('profiles'), findsOneWidget);
    await press(tester, find.text('Save'));

    expect(focusIn(find.byKey(const Key('form-add-profiles'))), isTrue);
  });

  testWidgets('a part on pages of its own', (tester) async {
    final model = FormModel(
      schema: const {
        'type': 'object',
        'properties': {
          'config': {'type': 'object', 'title': 'Settings'},
        },
      },
      form: const {
        'fields': {
          'config': {'widget': 'pages'},
        },
      },
      partFor: (field) => field.path == 'config'
          ? FormPartReady(
              'dvb',
              schema: const {
                'type': 'object',
                'properties': {
                  'adapter': {'type': 'integer', 'title': 'Adapter'},
                },
              },
            )
          : null,
    );
    addTearDown(model.dispose);
    await page(tester, model);

    expect(field('config.adapter'), findsNothing);
    expect(find.text('None'), findsNothing);
    await press(tester, row('config'));
    await tester.enterText(field('config.adapter'), '2');
    await back(tester);
    expect(model.read('config.adapter'), 2);
  });

  testWidgets('a screen reader hears a row and the page it opens', (
    tester,
  ) async {
    final semantics = tester.ensureSemantics();
    await page(tester, draft());

    expect(
      tester.getSemantics(find.text('Sources')),
      isSemantics(isButton: true, hasTapAction: true),
    );
    expect(
      find.bySemanticsLabel(RegExp(r'Sources[\s\S]*2 entries')),
      findsOneWidget,
    );
    await press(tester, row('sources'));
    expect(
      tester.getSemantics(
        find.descendant(of: head, matching: find.text('Sources')),
      ),
      isSemantics(isHeader: true),
    );
    semantics.dispose();
  });

  testWidgets('a map inside an entry is named by the app\'s choices', (
    tester,
  ) async {
    final model = draftOf(
      {
        'type': 'object',
        'properties': {
          'groups': {
            'type': 'array',
            'title': 'Groups',
            'items': {
              'type': 'object',
              'properties': {
                'limits': {
                  'type': 'object',
                  'title': 'Limits',
                  'propertyNames': {
                    'enum': ['cpu'],
                  },
                  'additionalProperties': {
                    'type': 'object',
                    'properties': {
                      'max': {'type': 'integer', 'title': 'Most'},
                    },
                  },
                },
              },
            },
          },
        },
      },
      form: {
        'fields': {
          'groups': {
            'widget': 'pages',
            'form': {
              'fields': {
                'limits': {'widget': 'pages'},
              },
            },
          },
        },
      },
      value: {
        'groups': [
          {
            'limits': {
              'cpu': {'max': 1},
            },
          },
        ],
      },
    )..words = const _AppWords();
    await page(tester, model);
    await press(tester, row('groups'));
    await press(tester, row('groups[0]'));
    await press(tester, row('groups[0].limits'));
    expect(find.text('Processor'), findsOneWidget);
  });

  testWidgets('under an app bar with a Back, the head leaves its arrow out', (
    tester,
  ) async {
    final arrow = find.descendant(of: head, matching: find.byTooltip('Back'));

    Future<void> show(AppBar bar, {bool first = false}) async {
      await tester.pumpWidget(const SizedBox());
      final model = draft();
      Widget screen(BuildContext context) => Scaffold(
        appBar: bar,
        body: CaneyForm(model: model, fills: true),
      );
      await tester.pumpWidget(
        MaterialApp(
          home: first
              ? Builder(builder: screen)
              : Builder(
                  builder: (context) => TextButton(
                    onPressed: () =>
                        Navigator.of(context)
                            .push(MaterialPageRoute<void>(builder: screen)),
                    child: const Text('Go'),
                  ),
                ),
        ),
      );
      await tester.pumpAndSettle();
      if (!first) await press(tester, find.text('Go'));
      await press(tester, row('sources'));
    }

    await show(AppBar(title: const Text('Server')));
    expect(arrow, findsNothing);
    expect(
      find.descendant(of: head, matching: find.text('Sources')),
      findsOneWidget,
    );
    // The one Back goes up a page.
    await press(tester, find.byTooltip('Back'));
    expect(head, findsNothing);
    expect(row('sources'), findsOneWidget);

    await show(AppBar(automaticallyImplyLeading: false));
    expect(arrow, findsOneWidget);
    await show(AppBar(leading: const Icon(Icons.menu)));
    expect(arrow, findsOneWidget);
    // Nothing below the first route: its bar draws no Back.
    await show(AppBar(), first: true);
    expect(arrow, findsOneWidget);
  });

  testWidgets('in Spanish', (tester) async {
    await page(
      tester,
      draft({
        'sources': [
          {'id': 'satellite'},
        ],
      }),
      language: 'es',
      problems: {'sources[0].id': 'Ocupado.'},
    );
    expect(find.text('1 entrada'), findsOneWidget);
    expect(find.text('Ninguno'), findsWidgets);
    expect(find.bySemanticsLabel(RegExp('Hay un problema')), findsOneWidget);
    await press(tester, row('sources'));
    expect(find.byTooltip('Atrás'), findsOneWidget);
    expect(find.byTooltip('Quitar satellite'), findsOneWidget);
  });
}
