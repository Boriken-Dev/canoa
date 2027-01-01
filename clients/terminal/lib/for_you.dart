import 'dart:async';

import 'package:canoa_client/asks/ask.dart';
import 'package:canoa_client/asks/asks_model.dart';
import 'package:caney_core/chords.dart';
import 'package:caney_tui/caney_tui.dart';

import 'chat.dart' show markdown, tr;
import 'host_session.dart' show sameFolder;

typedef _Action = FutureOr<void> Function();

/// A picker and a separate draft for the asks on the conversation's host.
final class ForYou {
  ForYou(this.model, this.workspace, {required this.plain});

  final AsksModel model;
  final String workspace;
  final bool plain;
  Set<String>? _known;
  final _fixed = <Line>[];
  final _text = InputLine(prompt: '› ');
  bool _editing = false;
  bool _postponing = false;
  Ask? _card;
  Ask? _printed;
  List<PickItem<_Action>> _items = [];
  Choice? _choice;
  NumberedList<_Action>? _numbered;
  String _number = '';
  String _heading = '';

  bool get open => _choice != null;
  int get count => model.error == null ? model.dueCount() : 0;

  bool takeNotice() {
    if (!model.loaded || model.error != null) return false;
    final known = _known;
    final asks = model.asks;
    _known = {for (final ask in asks) ask.id};
    return known != null &&
        asks.any((ask) => !known.contains(ask.id) && ask.due(model.now));
  }

  Future<String?> show() async {
    if (!model.offered) return tr('foryou_unavailable');
    if (!model.loaded || model.error != null) await model.start();
    if (!model.offered) return tr('foryou_unavailable');
    if (model.error case final why?) {
      return tr('asks.failed', {'why': why.split(RegExp(r'[\r\n]')).first});
    }
    if (model.asks.isEmpty) return tr('asks.empty.open');
    _list();
    return null;
  }

  bool _here(Ask ask) => sameFolder(workspace, ask.workspace);

  void _list() {
    _card = _printed = null;
    _postponing = false;
    _menu(tr('asks.title'), [
      for (final here in [true, false])
        for (final group in AskGroup.values)
          for (final ask in model.shown(group).where((a) => _here(a) == here))
            _item(
              [
                disclose(ask.title),
                _state(ask),
                if (!here && ask.workspace.isNotEmpty) disclose(ask.workspace),
              ].join(' · '),
              () => _showCard(model[ask.id] ?? ask),
            ),
      _item(tr('foryou_back'), _close),
    ]);
  }

  void _close() {
    _card = _printed = null;
    _choice = null;
    _numbered = null;
    _items = [];
    _editing = false;
  }

  PickItem<_Action> _item(String label, _Action action) =>
      PickItem(action, label: label);

  void _menu(String title, List<PickItem<_Action>> items) {
    _heading = title;
    _items = items;
    _number = '';
    _choice = Choice([for (final item in items) item.label]);
    _numbered = NumberedList(items, again: tr('pick_again'));
    if (plain) _fixed.add([Span(title, Style.bold)]);
  }

  void _showCard(Ask ask) {
    final id = ask.id;
    _card = ask;
    _postponing = false;
    model.openThread(id);
    final draft = model.draft(id);
    final answering =
        ask.state == AskState.open ||
        ask.state == AskState.answered && draft.editing;
    final writing = answering || ask.state == AskState.delivered;
    _menu(disclose(ask.title), [
      if (answering)
        for (final choice in ask.choices)
          _item(
            [
              if (draft.choices.contains(choice.id)) '✓',
              disclose(choice.label),
              if (choice.detail case final detail?) disclose(detail),
              if (choice.recommended) tr('asks.recommended'),
            ].join(' · '),
            () {
              model.pick(id, choice.id, on: !draft.choices.contains(choice.id));
              _showCard(ask);
            },
          ),
      if (writing)
        _item(tr('asks.text_label'), () {
          _text.clear();
          _text.before = draft.text;
          _editing = true;
        }),
      if (answering && !draft.empty)
        _item(
          tr(
            ask.state == AskState.answered
                ? 'asks.send_changed'
                : 'asks.answer',
          ),
          () => _act(ask, model.answer(id)),
        ),
      if (writing && draft.text.trim().isNotEmpty)
        _item(tr('asks.ask_back'), () => _act(ask, model.askBack(id))),
      if (ask.state == AskState.open)
        if (ask.later(model.now))
          _item(tr('asks.show_now'), () => _act(ask, model.later(id, null)))
        else
          _item(tr('asks.later'), () => _later(ask)),
      if (ask.state == AskState.open || ask.state == AskState.answered)
        _item(tr('asks.dismiss'), () => _act(ask, model.decideYourself(id))),
      if (ask.state == AskState.answered)
        if (draft.editing)
          _item(tr('asks.keep_answer'), () {
            model.keep(id);
            _showCard(ask);
          })
        else
          _item(tr('asks.change_answer'), () {
            model.change(id);
            _showCard(ask);
          }),
      if (ask.state == AskState.dismissed || ask.state == AskState.withdrawn)
        _item(tr('asks.reopen'), () => _act(ask, model.reopen(id))),
      _item(tr('foryou_back'), _list),
    ]);
  }

  void _later(Ask ask) {
    _postponing = true;
    _menu(tr('asks.later'), [
      for (final name in askLaterOffers(model.now).keys)
        _item(
          tr('asks.later.$name'),
          () => _act(ask, model.later(ask.id, askLaterOffers(model.now)[name])),
        ),
      _item(tr('foryou_back'), () => _showCard(ask)),
    ]);
  }

  Future<void> _act(Ask ask, Future<bool> result) async {
    final ok = await result;
    if (model.problem(ask.id) case final problem? when !ok) {
      _say(
        problem.moved
            ? tr('asks.moved')
            : tr('asks.action_failed', {'why': problem.message}),
      );
    }
    _showCard(model[ask.id] ?? ask);
  }

  void back() {
    if (_editing) {
      _editing = false;
    } else if (_card case final ask? when _postponing) {
      _showCard(model[ask.id] ?? ask);
    } else if (_card != null) {
      _list();
    } else {
      _close();
    }
  }

  Future<void> press(Stroke stroke) async {
    final ask = _card;
    final enter = stroke.chord == const Chord('Enter');
    if (_editing && ask != null) {
      if (enter) {
        _editing = false;
        model.draft(ask.id).seen ??= ask;
        model.write(ask.id, _text.text);
        if (!_changed(ask)) _showCard(ask);
      } else {
        _text.press(stroke);
      }
      return;
    }
    if (stroke.pasted) return;
    final _Action? action;
    if (plain) {
      action = _numbered?.press(stroke)?.value;
    } else {
      if (stroke.chord == null && RegExp(r'^\d+$').hasMatch(stroke.text)) {
        _number += stroke.text;
        _choice?.selected = null;
        _choice?.press(Stroke.typed(_number));
        return;
      }
      _number = '';
      final index = _choice?.press(stroke);
      action = index == null ? null : _items[index].value;
    }
    if (action != null && (ask == null || !_changed(ask))) await action();
  }

  bool _changed(Ask ask) {
    final newer = model[ask.id];
    if (newer == null || newer.revision == ask.revision) return false;
    model.draft(ask.id).seen = newer;
    _say(tr('asks.moved'));
    _showCard(newer);
    return true;
  }

  String _state(Ask ask) => ask.later(model.now)
      ? tr('asks.state.later', {
          'when': ask.laterUntil!.toLocal().toString().substring(0, 16),
        })
      : tr('asks.state.${ask.state.name}');

  void _say(String text) {
    for (final line in text.replaceAll('\r\n', '\n').split('\n')) {
      _fixed.add([Span(disclose(line))]);
    }
  }

  void _details(Ask ask) {
    _fixed.add([Span(disclose(ask.title), Style.bold)]);
    _say(
      [
        tr('asks.kind.${ask.kind.name}'),
        _state(ask),
        if (ask.agent case final agent?) tr('asks.from', {'agent': agent}),
        if (ask.workspace.isNotEmpty) ask.workspace,
      ].join(' · '),
    );
    if (ask.details.isNotEmpty) _fixed.addAll(markdown(ask.details));
    if (ask.meanwhile case final meanwhile?) {
      _say(tr('asks.meanwhile'));
      _say(meanwhile);
    }
    if (ask.neededBy case final due?) _say(tr('asks.needed_by', {'when': due}));
    if (ask.references.isNotEmpty) {
      _say(tr('asks.references'));
      for (final reference in ask.references) {
        _say('  $reference');
      }
    }
    if (ask.choices.isNotEmpty) {
      _say(tr(ask.multiple ? 'asks.pick_many' : 'asks.pick_one'));
      for (final choice in ask.choices) {
        _say('  ${choice.label}');
        if (choice.detail case final detail?) _say('  $detail');
      }
    }
    if (ask.answer case final answer?) {
      _say(tr('asks.your_answer'));
      for (final choice in ask.picked) {
        _say('  ${choice.label}');
      }
      if (answer.text case final text?) _say(text);
    }
    if (ask.thread.isNotEmpty) {
      _say(tr('asks.thread'));
      for (final line in ask.thread) {
        final who = tr(
          line.by == AskAuthor.person ? 'asks.thread.you' : 'asks.thread.agent',
        );
        _say('$who · ${line.text}');
      }
    }
    if (model.draft(ask.id).choicesChanged) _say(tr('asks.choices_changed'));
  }

  void draw(List<Line> fixed, List<Line> live, TerminalSize size) {
    if (_card case final card?) {
      final latest = model[card.id];
      final shown = latest != null && latest.revision == card.revision
          ? latest
          : card;
      if (!identical(_printed, shown)) {
        _printed = shown;
        _details(shown);
      }
    }
    fixed.addAll(_fixed);
    _fixed.clear();
    if (_editing) {
      final prompt = tr('asks.text_label');
      live.add([Span(prompt, Style.bold)]);
      if (!plain) {
        live.addAll(
          _text.lines().map(
            (line) => [
              for (final span in line) Span(disclose(span.text), span.style),
            ],
          ),
        );
      }
      return;
    }
    if (plain) {
      fixed.addAll(_numbered!.unwritten());
      return;
    }
    live.add([Span(oneRow(_heading, size.columns), Style.bold)]);
    final choice = _choice!;
    final rows = (size.rows - 4).clamp(1, _items.length);
    final first = ((choice.selected ?? 0) - rows ~/ 2).clamp(
      0,
      _items.length - rows,
    );
    live.addAll(
      choice
          .lines()
          .skip(first)
          .take(rows)
          .map(
            (line) => [
              Span(oneRow(line.single.text, size.columns), line.single.style),
            ],
          ),
    );
  }
}
