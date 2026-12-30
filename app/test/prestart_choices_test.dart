// The models and efforts of a source are asked once it is chosen, before any session starts: the composer says it is listing them
// while the host answers, then offers them; and a source that has accounts is asked as the account chosen, again when the choice
// changes.
import 'dart:async';
import 'dart:convert';

import 'package:canoa/chat/agent_events.dart' show Choice, ConfigOption;
import 'package:canoa/chat/session_options.dart' show OptionRole, PendingChoice, optionIn;
import 'package:canoa/ledger/session_ledger.dart';
import 'package:canoa/session_store.dart';
import 'package:canoa/sources/source_choices.dart';
import 'package:canoa/sources/sources.dart';
import 'package:material_ui/material_ui.dart';
import 'package:flutter_test/flutter_test.dart';

import 'fixtures/app_fixture.dart';
import 'fixtures/options_agent.dart';
import 'fixtures/source_choices.dart';

SessionStore _store() => SessionStore(ledger: SessionLedger(MemoryLedgerBackend()));

String _pill(WidgetTester tester, String key) => [
  for (final element in find.descendant(of: find.byKey(Key(key)), matching: find.byType(Text)).evaluate()) (element.widget as Text).data,
].join();

void main() {
  const claude = AgentSource.hosted('Claude', harness: 'claude', local: true);

  testWidgets('the composer says it is listing the models while the host answers, then offers them', (tester) async {
    final answer = Completer<SourceChoices?>();
    final agent = OptionsAgent(modes: OptionsAgent.claudeModes);
    await pumpApp(tester, _store(), linked: agent.openLink, askChoices: (source) => source.label == 'Claude' ? answer.future : Future.value(fixtureChoices(source.label)));
    await newSession(tester);
    await chooseSource(tester, 'Claude');
    await openFolder(tester);
    await tester.pump();
    expect(_pill(tester, 'option-model'), 'Listing models…');
    expect(find.text('Model: after start'), findsNothing);
    answer.complete(fixtureChoices('Claude'));
    await tester.pump(const Duration(milliseconds: 50));
    await tester.pump(const Duration(milliseconds: 50));
    expect(_pill(tester, 'option-model'), isNot(anyOf('Listing models…', 'Model: after start')));
    expect(agent.starts, isEmpty, reason: 'nothing started to list them');
    await finish(tester);
  });

  test('a draft is asked as the account chosen, and asked again when the choice changes', () async {
    final asked = <String?>[];
    final store = SessionStore()
      ..choicesLoader = ((source) async {
        asked.add(null);
        return fixtureChoices(source.label);
      })
      ..accountChoicesLoader = ((source, account) async {
        asked.add(account);
        return fixtureChoices(source.label);
      })
      ..defaultAccountOf = (source) => 'first';
    final draft = store.createDraft(source: claude);
    await Future<void>.delayed(const Duration(milliseconds: 20));
    expect(asked, ['first'], reason: 'the first usable account is the one a session would start on');
    store.setAccount(draft, 'second');
    await Future<void>.delayed(const Duration(milliseconds: 20));
    expect(asked, ['first', 'second']);
    store.setAccount(draft, 'second');
    await Future<void>.delayed(const Duration(milliseconds: 20));
    expect(asked, ['first', 'second'], reason: 'the same choice asks nothing more');
    expect(store.choicesOf(claude), isNotNull);
  });

  test('a model chosen on one account is taken back when the account chosen does not list it', () async {
    final big = SourceChoices.parse(jsonEncode(claudeAnswer));
    final small = SourceChoices.parse(jsonEncode({
      'known': true,
      'models': [
        {'id': 'haiku', 'name': 'Haiku', 'efforts': <String>[]},
      ],
    }));
    final store = SessionStore()
      ..choicesLoader = ((source) async => big)
      ..accountChoicesLoader = ((source, account) async => account == 'small' ? small : big)
      ..defaultAccountOf = (source) => 'big';
    final draft = store.createDraft(source: claude);
    await Future<void>.delayed(const Duration(milliseconds: 20));
    draft.chat.holdChoice(const PendingChoice('model', OptionRole.model, 'opus', byPerson: true));
    store.setAccount(draft, 'small');
    await Future<void>.delayed(const Duration(milliseconds: 20));
    expect(draft.pending.values.where((choice) => choice.role == OptionRole.model), isEmpty, reason: 'the small account lists no opus');
    draft.chat.holdChoice(const PendingChoice('model', OptionRole.model, 'haiku', byPerson: true));
    store.setAccount(draft, 'big');
    await Future<void>.delayed(const Duration(milliseconds: 20));
    expect(draft.pending.values.where((choice) => choice.role == OptionRole.model).map((choice) => choice.value), ['haiku'], reason: 'the big account lists it too');
  });

  test('a host that cannot ask as an account is asked as the machine\'s own login', () async {
    final asked = <String?>[];
    final store = SessionStore()
      ..choicesLoader = ((source) async {
        asked.add(null);
        return fixtureChoices(source.label);
      })
      ..accountChoicesLoader = ((source, account) async => null)
      ..defaultAccountOf = (source) => 'first';
    store.createDraft(source: claude);
    await Future<void>.delayed(const Duration(milliseconds: 20));
    expect(asked, [null]);
    expect(store.choicesOf(claude)!.known, isTrue);
  });

  test('a host that answers for an account with no list says why, and its draft shows no model from another login', () async {
    final store = SessionStore()
      ..choicesLoader = ((source) async => fixtureChoices(source.label))
      ..accountChoicesLoader = ((source, account) async => SourceChoices(known: false, unknownBecause: '$account is signed out'))
      ..defaultAccountOf = (source) => 'first';
    final draft = store.createDraft(source: claude);
    await Future<void>.delayed(const Duration(milliseconds: 20));
    expect(store.choicesFor(draft)!.unknownBecause, 'first is signed out');
    expect(optionIn(store.optionsOf(draft), OptionRole.model), isNull);
  });

  test('a draft on an account shows that account\'s chat models and no model an earlier session offered', () async {
    final listing = SourceChoices.parse(jsonEncode({
      'known': true,
      'models': [
        {'id': 'acme/chat-large', 'name': 'Chat Large', 'efforts': <String>[], 'capabilities': ['chat']},
        {'id': 'acme/embed', 'name': 'Embed', 'efforts': <String>[], 'capabilities': ['embed']},
        {'id': 'acme/unreported', 'name': 'Unreported', 'efforts': <String>[]},
      ],
    }));
    final ledger = SessionLedger(MemoryLedgerBackend());
    ledger.rememberSource(
      claude.label,
      options: [
        ConfigOption(id: 'model', label: 'Model', current: '', category: 'model', choices: [const Choice('opus', 'Opus')]),
        ConfigOption(id: 'effort', label: 'Effort', current: '', category: 'thought_level', choices: [const Choice('high', 'High')]),
      ],
      images: true,
      files: true,
    );
    final store = SessionStore(ledger: ledger)
      ..choicesLoader = ((source) async => fixtureChoices(source.label))
      ..accountChoicesLoader = ((source, account) async => listing)
      ..defaultAccountOf = (source) => 'gateway';
    final draft = store.createDraft(source: claude);
    await Future<void>.delayed(const Duration(milliseconds: 20));
    final model = optionIn(store.optionsOf(draft), OptionRole.model)!;
    expect([for (final choice in model.choices) choice.value], ['acme/chat-large', 'acme/unreported']);
    expect([for (final choice in model.choices) choice.label], ['Chat Large', 'Unreported'], reason: 'the wire id is not the label');
    expect(optionIn(store.optionsOf(draft), OptionRole.effort), isNull, reason: 'the efforts an earlier session offered are not this account\'s');
  });

  test('what was asked for another account is not shown for the draft\'s own while its list is on the way', () async {
    final slow = Completer<SourceChoices?>();
    final store = SessionStore()
      ..choicesLoader = ((source) async => fixtureChoices(source.label))
      ..accountChoicesLoader = ((source, account) => account == 'second' ? slow.future : Future.value(fixtureChoices(source.label)))
      ..defaultAccountOf = (source) => 'first';
    final draft = store.createDraft(source: claude);
    await Future<void>.delayed(const Duration(milliseconds: 20));
    expect(store.choicesFor(draft), isNotNull);
    store.setAccount(draft, 'second');
    expect(store.choicesFor(draft), isNull, reason: 'the first account\'s list is not the second\'s');
    expect(store.isAskingChoices(claude), isTrue);
    slow.complete(SourceChoices(known: false, unknownBecause: 'second is signed out'));
    await Future<void>.delayed(const Duration(milliseconds: 20));
    expect(store.choicesFor(draft)!.unknownBecause, 'second is signed out');
  });

  test('a draft is asked again when the accounts the host lists are discovered or change', () async {
    final asked = <String?>[];
    String? discovered;
    final store = SessionStore()
      ..choicesLoader = ((source) async {
        asked.add(null);
        return fixtureChoices(source.label);
      })
      ..accountChoicesLoader = ((source, account) async {
        asked.add(account);
        return fixtureChoices(source.label);
      })
      ..defaultAccountOf = ((source) => discovered);
    final draft = store.createDraft(source: claude);
    await Future<void>.delayed(const Duration(milliseconds: 20));
    expect(asked, [null], reason: 'no account is known yet: the machine\'s own login is asked');
    discovered = 'found';
    store.accountsChanged();
    await Future<void>.delayed(const Duration(milliseconds: 20));
    expect(asked, [null, 'found']);
    expect(store.effectiveAccountOf(draft), 'found');
    store.accountsChanged();
    await Future<void>.delayed(const Duration(milliseconds: 20));
    expect(asked, [null, 'found'], reason: 'nothing changed, nothing is asked');
    discovered = null;
    store.accountsChanged();
    await Future<void>.delayed(const Duration(milliseconds: 20));
    expect(asked, [null, 'found', null], reason: 'the account is gone: the machine\'s own login lists again');
  });

  test('a failed, empty, or id-less refresh keeps the last good model list with its age and reason', () async {
    SourceChoices next = fixtureChoices('Claude')!;
    final store = SessionStore()
      ..choicesLoader = ((source) async => next)
      ..accountChoicesLoader = ((source, account) async => next)
      ..defaultAccountOf = (source) => 'work';
    final draft = store.createDraft(source: claude);
    await Future<void>.delayed(const Duration(milliseconds: 20));
    final goodIds = [for (final m in store.choicesFor(draft)!.models) m.id];
    expect(goodIds, isNotEmpty);

    // Empty list (data: [])
    next = SourceChoices.parse(jsonEncode({'known': true, 'models': <Object?>[]}))!;
    await store.askChoicesAgain(claude);
    final afterEmpty = store.choicesFor(draft)!;
    expect(afterEmpty.known, isTrue);
    expect(afterEmpty.isStale, isTrue);
    expect(afterEmpty.staleBecause, contains('empty'));
    expect(afterEmpty.ageSeconds, isNotNull);
    expect([for (final m in afterEmpty.models) m.id], goodIds);

    // Rows without ids
    next = SourceChoices.parse(jsonEncode({
      'known': true,
      'models': [
        {'id': '', 'name': 'Missing'},
        {'name': 'No id'},
      ],
    }))!;
    await store.askChoicesAgain(claude);
    final afterIdless = store.choicesFor(draft)!;
    expect(afterIdless.known, isTrue);
    expect(afterIdless.isStale, isTrue);
    expect([for (final m in afterIdless.models) m.id], goodIds);

    // Explicit failure (500)
    next = const SourceChoices(known: false, unknownKind: UnknownKind.failed, unknownBecause: 'HTTP 500');
    await store.askChoicesAgain(claude);
    final after500 = store.choicesFor(draft)!;
    expect(after500.known, isTrue);
    expect(after500.isStale, isTrue);
    expect(after500.staleBecause, 'HTTP 500');
    expect([for (final m in after500.models) m.id], goodIds);
  });

  testWidgets('a stale model list shows both its age and the failure reason in the composer and picker', (tester) async {
    final nowSeconds = DateTime.now().millisecondsSinceEpoch ~/ 1000;
    final stale = SourceChoices.parse(jsonEncode({
      ...claudeAnswer,
      'stale_because': 'gateway returned HTTP 500',
      'age_seconds': 900,
      'listed_at': nowSeconds - 900,
    }))!;
    final agent = OptionsAgent(modes: OptionsAgent.claudeModes);
    await pumpApp(tester, _store(), linked: agent.openLink, askChoices: (source) async => stale);
    await newSession(tester);
    await chooseSource(tester, 'Claude');
    await openFolder(tester);
    await settle(tester);

    // Composer model pill shows the warning tooltip with both age and reason while keeping the models.
    final tooltip = tester.widget<Tooltip>(find.descendant(of: find.byKey(const Key('option-model')), matching: find.byType(Tooltip)));
    expect(tooltip.message, contains('15m ago'));
    expect(tooltip.message, contains('gateway returned HTTP 500'));

    // Opening the model picker shows the stale banner with age, failure reason, and the models still selectable.
    await tester.tap(find.byKey(const Key('option-model')));
    await settle(tester);
    expect(find.byKey(const Key('picker-models-stale')), findsOneWidget);
    expect(find.textContaining('15m ago'), findsOneWidget);
    expect(find.textContaining('gateway returned HTTP 500'), findsOneWidget);
    expect(find.byKey(const Key('picker-models-retry')), findsOneWidget);
    expect(find.byKey(const ValueKey('model-choice=sonnet')), findsOneWidget);
    await finish(tester);
  });
}
