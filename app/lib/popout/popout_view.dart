import 'dart:async';

import 'package:caney/shell.dart' show ShellNotices;
import 'package:coqui_acp_chat/coqui_acp_chat.dart' as model;
import 'package:coqui_acp_chat_ui/coqui_acp_chat_ui.dart' as chat;
import 'package:material_ui/material_ui.dart';

import '../chat/answer_lines.dart';
import '../chat/request_ending_card.dart';
import '../chat/attach_drop.dart';
import '../chat/composer.dart';
import '../chat/kept_terminals.dart';
import '../chat/side_chat.dart';
import '../chat/session_views.dart' show SessionPermissionCard, appName;
import '../l10n/app_text.dart';
import '../session_store.dart';
import '../theme/look.dart';
import '../voice/reply_speaker.dart';
import 'popout_conversation.dart';
import '../chat/web_picture.dart';

/// A conversation in a window of its own: the transcript, what the agent waits on, and the app's own composer, drawn over a
/// [PopoutConversation], the conversation the main window holds. It keeps nothing of the conversation itself; what the person does
/// here is asked of the conversation, and what comes of it, or of an answer given elsewhere, shows as the next state.
class PopoutChat extends StatefulWidget {
  const PopoutChat({super.key, required this.conversation, this.kit = const ComposerKit(), this.onDock, this.renderers = chat.ChatRenderers.none, this.speaker});

  /// Reads replies aloud; null for none, which leaves voice mode's switch out.
  final ReplySpeaker? speaker;

  final PopoutConversation conversation;

  /// What the composer offers beyond the conversation: the main window's own.
  final ComposerKit kit;

  /// Called after the conversation has detached, to close the window.
  final VoidCallback? onDock;

  final chat.ChatRenderers renderers;

  @override
  State<PopoutChat> createState() => _PopoutChatState();
}

class _PopoutChatState extends State<PopoutChat> {
  final _input = TextEditingController();
  final _focus = FocusNode();
  final _terminals = KeptTerminals();
  StreamSubscription<model.ChatEvent>? _events;
  String? _problem;

  model.ChatSession get _session => widget.conversation.session;

  @override
  void initState() {
    super.initState();
    _input
      ..text = widget.conversation.canoa.draftText
      ..addListener(_keepText);
    _session.addListener(_changed);
    // What goes with the next message, and what the controls offer, change in the store.
    widget.conversation.store.addListener(_changed);
    // Whether anything can be read aloud can change after the transcript was first drawn.
    widget.speaker?.addListener(_changed);
    _events = _session.events.listen(_event);
    unawaited(widget.conversation.done.then((_) => _changed()));
  }

  @override
  void dispose() {
    _session.removeListener(_changed);
    widget.conversation.store.removeListener(_changed);
    widget.speaker?.removeListener(_changed);
    unawaited(_events?.cancel());
    _input
      ..removeListener(_keepText)
      ..dispose();
    _focus.dispose();
    super.dispose();
  }

  void _keepText() => widget.conversation.store.keepDraftText(widget.conversation.canoa, _input.text);

  void _changed() {
    if (mounted) setState(() {});
  }

  /// Says who answered a request this window was showing, when that was not this window.
  void _event(model.ChatEvent event) {
    if (event is! model.PermissionSettledEvent || !mounted) return;
    final outcome = event.question.outcome;
    final by = outcome?.by;
    if (outcome == null || outcome.how != model.Settlement.answered || by == null || by == widget.conversation.clientId) return;
    final name = _session.clients.where((c) => c.id == by).firstOrNull?.name ?? by;
    ShellNotices.maybeOf(context)?.show('Answered in $name.');
  }

  Future<void> _send({bool steer = false}) async {
    final text = _input.text;
    final canoa = widget.conversation.canoa;
    final store = widget.conversation.store;
    // `/btw` and a question is a side chat, as in the main window: nothing of it reaches the conversation.
    if (sideQuestionOf(text) case final question?) {
      _input.clear();
      unawaited(showSideChat(context, store: store, parent: canoa, question: question, renderers: widget.renderers));
      return;
    }
    if (text.trim().isEmpty && canoa.attachments.isEmpty) return;
    _input.clear();
    try {
      await widget.conversation.send(text, steer: steer);
      if (mounted) setState(() => _problem = null);
    } catch (error) {
      if (!mounted) {
        if (canoa.draftText.isEmpty) store.keepDraftText(canoa, text);
        return;
      }
      if (_input.text.isEmpty) _input.text = text;
      setState(() => _problem = 'Not sent: ${error is StateError ? error.message : error}');
    }
  }

  Future<void> _dock() async {
    await widget.conversation.detach();
    widget.onDock?.call();
  }

  @override
  Widget build(BuildContext context) {
    final session = _session;
    final view = widget.conversation;
    final working = session.status == model.ChatStatus.working;
    final waiting = session.pendingPermissions.firstOrNull;
    final asking = session.pendingQuestions.firstOrNull;
    final agent = chat.shortLine(session.agent) ?? 'The agent';
    return Scaffold(
      body: Column(children: [
        Material(
          color: context.shellLook.bar,
          child: Padding(
            padding: const EdgeInsets.symmetric(horizontal: 12, vertical: 8),
            child: Row(children: [
              Expanded(
                child: Column(crossAxisAlignment: CrossAxisAlignment.start, children: [
                  Text(session.title, maxLines: 1, overflow: TextOverflow.ellipsis,
                      style: const TextStyle(fontSize: 17, fontWeight: FontWeight.w600)),
                  Text([agent, if (session.cwd != null) session.cwd!].join(' · '),
                      maxLines: 1, overflow: TextOverflow.ellipsis, style: Theme.of(context).textTheme.bodySmall),
                ]),
              ),
              IconButton(
                key: const Key('dock-back'),
                tooltip: 'Bring back to the main window',
                icon: const Icon(Icons.close_fullscreen),
                onPressed: view.isOpen ? () => unawaited(_dock()) : null,
              ),
            ]),
          ),
        ),
        if (!view.isOpen)
          MaterialBanner(
            content: const Text('The main window no longer holds this conversation.'),
            actions: [TextButton(onPressed: widget.onDock, child: const Text('Close'))],
          ),
        Expanded(
          child: AttachDrop(
            store: view.store,
            session: view.canoa,
            kit: widget.kit,
            child: chat.ChatTranscript(
              entries: withAnswers(context, view.canoa, [for (final message in session.messages) chat.ModelEntry(message)], now: view.store.clock()),
              terminals: _terminals.of(session.terminals),
              plan: session.plan,
              working: working,
              agentName: session.agent,
              renderers: withWebPictures(widget.renderers),
            ),
          ),
        ),
        for (final message in session.steering)
          Padding(
            padding: const EdgeInsets.symmetric(horizontal: 12, vertical: 4),
            child: Text(
              context.t('queue.on_its_way', {'text': message.text}),
              maxLines: 1,
              overflow: TextOverflow.ellipsis,
              style: Theme.of(context).textTheme.bodySmall,
            ),
          ),
        if (session.queue.isNotEmpty)
          Padding(
            padding: const EdgeInsets.symmetric(horizontal: 12, vertical: 4),
            child: Text(
              session.queue.length == 1 ? '1 message waits for this turn to end.' : '${session.queue.length} messages wait for this turn to end.',
              key: const Key('popout-queue'),
              style: Theme.of(context).textTheme.bodySmall,
            ),
          ),
        if (waiting != null)
          // The card the main window draws, from the same place; this window's answers go by its own name, and may be refused.
          SessionPermissionCard(
            key: ValueKey('permission-${waiting.id}'),
            store: view.store,
            session: view.canoa,
            question: waiting,
            by: view.clientId,
            answer: (option) => view.choosePermission(waiting, option),
            cancel: () => view.choosePermission(waiting, null),
            keyHints: false,
          ),
        if (waiting == null && view.canoa.ending != null) RequestEndingCard(store: view.store, session: view.canoa),
        if (asking != null)
          chat.QuestionCard(
            key: ValueKey('question-${asking.id}'),
            request: asking.request,
            agent: session.agent,
            more: session.pendingQuestions.length - 1,
            host: appName,
            onAnswer: (answer) => view.answerQuestion(asking, answer),
          ),
        if (_problem != null)
          Padding(
            padding: const EdgeInsets.symmetric(horizontal: 12, vertical: 4),
            child: Text(_problem!, style: TextStyle(color: Theme.of(context).colorScheme.error)),
          ),
        Container(
          padding: const EdgeInsets.fromLTRB(12, 8, 12, 20),
          child: Center(
            heightFactor: 1,
            child: ConstrainedBox(
              constraints: BoxConstraints(maxWidth: context.chatLook.messageWidth + 100),
              child: SessionComposer(
                store: view.store,
                session: view.canoa,
                controller: _input,
                focusNode: _focus,
                kit: widget.kit,
                speaker: widget.speaker,
                onSend: () => unawaited(_send()),
                onSteer: view.isOpen ? () => unawaited(_send(steer: true)) : null,
                enabled: view.isOpen &&
                    !view.store.isStarting(view.canoa) &&
                    const {SessionStatus.preview, SessionStatus.connected, SessionStatus.working}.contains(view.canoa.status),
                working: working,
                onStop: view.isOpen ? view.cancel : null,
                commands: view.canoa.commands,
              ),
            ),
          ),
        ),
      ]),
    );
  }
}
