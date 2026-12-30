/// One ask: what it is, everything the agent wrote to decide it, and the answer, given where it is read. After answering, the card
/// says what became of the answer; a settled one stays readable.
library;

import 'package:canoa_client/asks/ask.dart';
import 'package:canoa_client/asks/asks_model.dart';
import 'package:coqui_acp_chat_ui/coqui_acp_chat_ui.dart' show AgentMarkdown, ChatLook, ChatLookOf;
import 'package:flutter/services.dart';
import 'package:material_ui/material_ui.dart';

import '../highlight/highlighted.dart' show markdownCode;
import '../l10n/app_text.dart';
import '../listenable.dart';
import '../rail/session_groups.dart' show ageLabel;
import 'ask_reference.dart';
import 'asks_feature.dart';
import '../chat/web_picture.dart';

/// A time as the person reads it: the hour today, the date and hour otherwise.
String askTime(BuildContext context, DateTime now, DateTime at) {
  final words = MaterialLocalizations.of(context);
  final time = words.formatTimeOfDay(TimeOfDay.fromDateTime(at), alwaysUse24HourFormat: MediaQuery.alwaysUse24HourFormatOf(context));
  return DateUtils.isSameDay(now, at) ? time : '${words.formatShortMonthDay(at)} $time';
}

IconData askIcon(AskKind kind) => switch (kind) {
  AskKind.question => Icons.help_outline,
  AskKind.todo => Icons.check_box_outlined,
  AskKind.review => Icons.rate_review_outlined,
};

class AskCard extends StatefulWidget {
  const AskCard({super.key, required this.feature, required this.id, required this.expanded, required this.onExpanded});

  final AsksFeature feature;
  final String id;
  final bool expanded;
  final ValueChanged<bool> onExpanded;

  @override
  State<AskCard> createState() => _AskCardState();
}

class _AskCardState extends State<AskCard> {
  final _text = TextEditingController();

  AsksModel get _model => widget.feature.model;

  @override
  void initState() {
    super.initState();
    _text.text = _model.draft(widget.id).text;
    _model.listenable.addListener(_sync);
  }

  /// Takes the words another view of this ask wrote, and empties the field once they are sent.
  void _sync() {
    final text = _model.draft(widget.id).text;
    if (_text.text != text) _text.value = TextEditingValue(text: text, selection: TextSelection.collapsed(offset: text.length));
  }

  @override
  void dispose() {
    _model.listenable.removeListener(_sync);
    _text.dispose();
    super.dispose();
  }

  @override
  Widget build(BuildContext context) {
    final ask = _model[widget.id];
    if (ask == null) return const SizedBox.shrink();
    if (widget.expanded) _model.openThread(ask.id);
    final look = context.chatLook;
    return Card.outlined(
      key: Key('ask-${ask.id}'),
      margin: const EdgeInsets.symmetric(horizontal: 12, vertical: 6),
      clipBehavior: Clip.antiAlias,
      child: Column(crossAxisAlignment: CrossAxisAlignment.stretch, children: [
        _head(context, ask),
        if (widget.expanded) Padding(padding: const EdgeInsets.fromLTRB(16, 0, 16, 12), child: _body(context, ask, look)),
      ]),
    );
  }

  String? _stateWord(BuildContext context, Ask ask) {
    if (ask.later(_model.now)) return context.t('asks.state.later', {'when': askTime(context, _model.now, ask.laterUntil!)});
    return ask.state == AskState.open ? null : context.t('asks.state.${ask.state.name}');
  }

  Widget _head(BuildContext context, Ask ask) {
    final look = context.chatLook;
    final muted = TextStyle(color: look.muted, fontSize: 12);
    final age = ageLabel(_model.now, ask.created);
    final conversation = widget.feature.actions.conversationTitle?.call(ask) ?? context.t('asks.conversation_elsewhere');
    final state = _stateWord(context, ask);
    return Semantics(
      expanded: widget.expanded,
      button: true,
      child: InkWell(
        key: Key('ask-head-${ask.id}'),
        onTap: () => widget.onExpanded(!widget.expanded),
        child: Padding(
          padding: const EdgeInsets.fromLTRB(16, 12, 8, 12),
          child: Row(crossAxisAlignment: CrossAxisAlignment.start, children: [
            Padding(
              padding: const EdgeInsets.only(top: 2),
              child: Icon(askIcon(ask.kind), size: 20, color: look.muted, semanticLabel: context.t('asks.kind.${ask.kind.name}')),
            ),
            const SizedBox(width: 12),
            Expanded(
              child: Column(crossAxisAlignment: CrossAxisAlignment.start, children: [
                Text(
                  ask.title,
                  maxLines: widget.expanded ? null : 2,
                  overflow: widget.expanded ? null : TextOverflow.ellipsis,
                  style: TextStyle(color: look.text, fontSize: 15, fontWeight: FontWeight.w600),
                ),
                const SizedBox(height: 4),
                Wrap(spacing: 10, runSpacing: 2, children: [
                  if (state != null) Text(state, key: Key('ask-state-${ask.id}'), style: muted.copyWith(fontWeight: FontWeight.w600, color: look.accent)),
                  Text(conversation, style: muted),
                  if (ask.agent case final agent?) Text(context.t('asks.from', {'agent': agent}), style: muted),
                  Text(age == 'now' ? context.t('asks.created_now') : context.t('asks.created', {'age': age}), style: muted),
                  if (ask.neededBy case final needed?) Text(context.t('asks.needed_by', {'when': needed}), style: muted.copyWith(color: look.warning)),
                ]),
              ]),
            ),
            Icon(widget.expanded ? Icons.expand_less : Icons.expand_more, color: look.muted),
          ]),
        ),
      ),
    );
  }

  Widget _label(BuildContext context, String text) => Padding(
    padding: const EdgeInsets.only(top: 12, bottom: 4),
    child: Semantics(header: true, child: Text(text, style: TextStyle(color: context.chatLook.muted, fontSize: 12, fontWeight: FontWeight.w600))),
  );

  Widget _boxed(BuildContext context, {Key? key, required List<Widget> children}) => Container(
    key: key,
    width: double.infinity,
    padding: const EdgeInsets.all(10),
    decoration: BoxDecoration(color: context.chatLook.surface, borderRadius: BorderRadius.circular(8)),
    child: Column(crossAxisAlignment: CrossAxisAlignment.start, children: children),
  );

  Widget _body(BuildContext context, Ask ask, ChatLook look) {
    final draft = _model.draft(ask.id);
    final answering = ask.state == AskState.open || (ask.state == AskState.answered && draft.editing);
    final following = ask.state == AskState.delivered;
    final problem = _model.problem(ask.id);
    return Column(crossAxisAlignment: CrossAxisAlignment.start, children: [
      if (ask.details.trim().isNotEmpty) AgentMarkdown(text: ask.details, code: markdownCode, picture: webPicture),
      if (ask.meanwhile case final meanwhile?) ...[
        _label(context, context.t('asks.meanwhile')),
        _boxed(context, key: Key('ask-meanwhile-${ask.id}'), children: [SelectableText(meanwhile)]),
      ],
      if (ask.references.isNotEmpty) ...[
        _label(context, context.t('asks.references')),
        AskReferences(ask: ask, actions: widget.feature.actions),
      ],
      if (ask.thread.isNotEmpty) ...[
        _label(context, context.t('asks.thread')),
        for (final line in ask.thread)
          Padding(
            padding: const EdgeInsets.only(bottom: 4),
            child: Text.rich(TextSpan(children: [
              TextSpan(
                text: '${context.t(line.by == AskAuthor.person ? 'asks.thread.you' : 'asks.thread.agent')}: ',
                style: const TextStyle(fontWeight: FontWeight.w600),
              ),
              TextSpan(text: line.text),
            ])),
          ),
      ],
      if (ask.reason case final reason?) Padding(padding: const EdgeInsets.only(top: 12), child: Text(context.t('asks.reason', {'why': reason}))),
      // Shown while the form is open too: what stands is what a new answer would replace.
      if (ask.answer != null) ...[
        _label(context, context.t('asks.your_answer')),
        _boxed(context, key: Key('ask-answer-${ask.id}'), children: [
          for (final choice in ask.picked) Text(choice.label, style: const TextStyle(fontWeight: FontWeight.w600)),
          if (ask.answer!.text case final text?) SelectableText(text),
        ]),
      ],
      ..._delivery(context, ask, look),
      if (problem != null)
        Padding(
          padding: const EdgeInsets.only(top: 10),
          child: Semantics(
            liveRegion: true,
            child: Text(
              problem.moved ? context.t('asks.moved') : context.t('asks.action_failed', {'why': problem.message}),
              key: Key('ask-problem-${ask.id}'),
              style: TextStyle(color: look.danger),
            ),
          ),
        ),
      if (answering || following) _form(context, ask, look, following: following),
      const SizedBox(height: 8),
      _actions(context, ask, answering: answering, following: following),
    ]);
  }

  /// What became of the person's last word.
  List<Widget> _delivery(BuildContext context, Ask ask, ChatLook look) {
    final continuing = _model.continuing(ask.id);
    if (ask.delivery == AskDelivery.nothing && !continuing) return const [];
    final held = ask.held != null && ask.delivery == AskDelivery.waiting && !continuing;
    // Trying at once helps where the host holds the turn, not where the conversation can take none or is busy with another.
    final canContinue = ask.delivery == AskDelivery.waiting &&
        ask.held != null &&
        !const {AskHold.unkept, AskHold.noAgent, AskHold.permission, AskHold.queued}.contains(ask.hold);
    return [
      const SizedBox(height: 10),
      Semantics(
        liveRegion: true,
        child: Column(key: Key('ask-delivery-${ask.id}'), crossAxisAlignment: CrossAxisAlignment.start, children: [
          Row(crossAxisAlignment: CrossAxisAlignment.start, children: [
            Padding(
              padding: const EdgeInsets.only(top: 2, right: 8),
              child: Icon(
                switch (ask.delivery) {
                  AskDelivery.given => Icons.done_all,
                  AskDelivery.notConfirmed => Icons.warning_amber_outlined,
                  _ => Icons.schedule,
                },
                size: 18,
                color: ask.delivery == AskDelivery.notConfirmed ? look.warning : look.muted,
              ),
            ),
            Expanded(
              child: held
                  ? Text(
                      switch (ask.hold) {
                        AskHold.noAgent => context.t('asks.hold.no_agent'),
                        final hold? => context.t('asks.hold.${hold.name}'),
                        null => context.t('asks.held', {'why': ask.held}),
                      },
                      key: Key('ask-held-${ask.id}'),
                    )
                  : Text(continuing
                        ? context.t('asks.continuing')
                        : context.t('asks.delivery.${ask.delivery == AskDelivery.notConfirmed ? 'not_confirmed' : ask.delivery.name}')),
            ),
          ]),
          if (continuing) Padding(padding: const EdgeInsets.only(top: 6), child: LinearProgressIndicator(semanticsLabel: context.t('asks.continuing'))),
          if (ask.delivery == AskDelivery.notConfirmed || (canContinue && !continuing))
            Padding(
              padding: const EdgeInsets.only(top: 4),
              child: Wrap(spacing: 8, children: [
                if (ask.delivery == AskDelivery.notConfirmed)
                  OutlinedButton(
                    key: Key('ask-send-again-${ask.id}'),
                    onPressed: _model.busy(ask.id) ? null : () => _model.sendAgain(ask.id),
                    child: Text(context.t('asks.send_again')),
                  ),
                if (canContinue)
                  OutlinedButton(
                    key: Key('ask-continue-${ask.id}'),
                    onPressed: () => _model.continueNow(ask.id),
                    child: Text(context.t('asks.continue')),
                  ),
              ]),
            ),
        ]),
      ),
    ];
  }

  Widget _choice(BuildContext context, AskChoice choice) => Wrap(spacing: 8, crossAxisAlignment: WrapCrossAlignment.center, children: [
    Text(choice.label),
    if (choice.recommended)
      Container(
        padding: const EdgeInsets.symmetric(horizontal: 8, vertical: 1),
        decoration: BoxDecoration(border: Border.all(color: context.chatLook.accent), borderRadius: BorderRadius.circular(10)),
        child: Text(context.t('asks.recommended'), style: TextStyle(color: context.chatLook.accent, fontSize: 12)),
      ),
  ]);

  Widget _form(BuildContext context, Ask ask, ChatLook look, {required bool following}) {
    final draft = _model.draft(ask.id);
    final choices = following ? const <AskChoice>[] : ask.choices;
    void submit() => following ? _model.askBack(ask.id) : _model.answer(ask.id);
    return CallbackShortcuts(
      bindings: {
        const SingleActivator(LogicalKeyboardKey.enter, control: true): submit,
        const SingleActivator(LogicalKeyboardKey.enter, meta: true): submit,
      },
      child: Column(crossAxisAlignment: CrossAxisAlignment.stretch, children: [
        if (choices.isNotEmpty) ...[
          _label(context, context.t(ask.multiple ? 'asks.pick_many' : 'asks.pick_one')),
          if (ask.multiple)
            for (final choice in choices)
              CheckboxListTile(
                key: Key('ask-choice-${ask.id}-${choice.id}'),
                value: draft.choices.contains(choice.id),
                onChanged: (on) => _model.pick(ask.id, choice.id, on: on ?? false),
                title: _choice(context, choice),
                subtitle: choice.detail == null ? null : Text(choice.detail!),
                controlAffinity: ListTileControlAffinity.leading,
                contentPadding: EdgeInsets.zero,
                dense: true,
              )
          else
            RadioGroup<String>(
              groupValue: draft.choices.firstOrNull,
              onChanged: (value) {
                if (value != null) _model.pick(ask.id, value);
              },
              child: Column(children: [
                for (final choice in choices)
                  RadioListTile<String>(
                    key: Key('ask-choice-${ask.id}-${choice.id}'),
                    value: choice.id,
                    title: _choice(context, choice),
                    subtitle: choice.detail == null ? null : Text(choice.detail!),
                    contentPadding: EdgeInsets.zero,
                    dense: true,
                  ),
              ]),
            ),
          if (draft.choicesChanged)
            Semantics(liveRegion: true, child: Text(context.t('asks.choices_changed'), style: TextStyle(color: look.warning))),
        ],
        const SizedBox(height: 10),
        TextField(
          key: Key('ask-text-${ask.id}'),
          controller: _text,
          onChanged: (value) => _model.write(ask.id, value),
          minLines: 1,
          maxLines: 6,
          decoration: InputDecoration(
            labelText: context.t('asks.text_label'),
            hintText: context.t(following ? 'asks.text_hint_follow_up' : 'asks.text_hint'),
            hintMaxLines: 3,
            border: const OutlineInputBorder(),
          ),
        ),
      ]),
    );
  }

  Widget _actions(BuildContext context, Ask ask, {required bool answering, required bool following}) {
    final model = _model;
    final draft = model.draft(ask.id);
    final busy = model.busy(ask.id);
    final written = draft.text.trim().isNotEmpty;
    // No button for a conversation this app has no way to.
    final titled = widget.feature.actions.conversationTitle;
    final open = titled != null && titled(ask) == null ? null : widget.feature.actions.openConversation;
    final now = model.now;
    return Wrap(spacing: 8, runSpacing: 4, crossAxisAlignment: WrapCrossAlignment.center, children: [
      if (answering)
        FilledButton(
          key: Key('ask-send-${ask.id}'),
          onPressed: busy || draft.empty ? null : () => model.answer(ask.id),
          child: Text(context.t(ask.state == AskState.answered ? 'asks.send_changed' : 'asks.answer')),
        ),
      if (answering || following)
        OutlinedButton(
          key: Key('ask-back-${ask.id}'),
          onPressed: busy || !written ? null : () => model.askBack(ask.id),
          child: Text(context.t('asks.ask_back')),
        ),
      if (ask.state == AskState.open && !ask.later(now))
        MenuAnchor(
          builder: (context, menu, _) => TextButton.icon(
            key: Key('ask-later-${ask.id}'),
            onPressed: busy ? null : () => menu.isOpen ? menu.close() : menu.open(),
            icon: const Icon(Icons.snooze, size: 18),
            label: Text(context.t('asks.later')),
          ),
          menuChildren: [
            for (final (name, until) in [
              ('hour', now.add(const Duration(hours: 1))),
              ('tomorrow', DateTime(now.year, now.month, now.day + 1, 9)),
              ('week', DateTime(now.year, now.month, now.day + 7, 9)),
            ])
              MenuItemButton(
                key: Key('ask-later-$name-${ask.id}'),
                onPressed: () => model.later(ask.id, until),
                child: Text(context.t('asks.later.$name')),
              ),
          ],
        ),
      if (ask.later(now))
        TextButton(
          key: Key('ask-show-now-${ask.id}'),
          onPressed: busy ? null : () => model.later(ask.id, null),
          child: Text(context.t('asks.show_now')),
        ),
      if (ask.state == AskState.open || ask.state == AskState.answered)
        Tooltip(
          message: context.t('asks.dismiss_tooltip'),
          child: TextButton(
            key: Key('ask-dismiss-${ask.id}'),
            onPressed: busy ? null : () => model.decideYourself(ask.id),
            child: Text(context.t('asks.dismiss')),
          ),
        ),
      if (ask.state == AskState.answered && !answering)
        OutlinedButton(key: Key('ask-change-${ask.id}'), onPressed: () => model.change(ask.id), child: Text(context.t('asks.change_answer'))),
      if (ask.state == AskState.answered && answering)
        TextButton(key: Key('ask-keep-${ask.id}'), onPressed: () => model.keep(ask.id), child: Text(context.t('asks.keep_answer'))),
      if (ask.state == AskState.dismissed || ask.state == AskState.withdrawn)
        TextButton(key: Key('ask-reopen-${ask.id}'), onPressed: busy ? null : () => model.reopen(ask.id), child: Text(context.t('asks.reopen'))),
      if (open != null)
        TextButton.icon(
          key: Key('ask-open-${ask.id}'),
          onPressed: () => open(ask),
          icon: const Icon(Icons.forum_outlined, size: 18),
          label: Text(context.t('asks.open_conversation')),
        ),
      if (busy) const SizedBox.square(dimension: 16, child: CircularProgressIndicator(strokeWidth: 2)),
    ]);
  }
}
