import 'package:canoa_client/acp/child_thread.dart';
import 'package:coqui_acp_chat/coqui_acp_chat.dart' as pkg;
import 'package:coqui_acp_chat_ui/coqui_acp_chat_ui.dart';
import 'package:material_ui/material_ui.dart';

import '../l10n/app_text.dart';
import '../session_store.dart';
import '../sources/source_icons.dart';
import '../theme/look.dart';
import '../voice/reply_reader.dart';
import 'answer_lines.dart';
import 'delegation_row.dart';
import 'delegation_view.dart';
import 'kept_terminals.dart';
import 'reply_voice.dart' show followReplies;
import 'session_views.dart';
import 'web_picture.dart';

/// Adds the desktop renderers to the shared child's transcript.
final class DesktopChildThread {
  DesktopChildThread(DelegateTask task) : thread = ChildThread(task);

  final ChildThread thread;
  final _terminals = KeptTerminals();

  void sync(DelegateTask task) => thread.sync(task);
  List<ChatEntryData> get entries => [for (final message in messages) ModelEntry(message)];
  List<pkg.ChatMessage> get messages => thread.messages;
  Map<String, pkg.TerminalView> get terminals => _terminals.of(thread.terminals);
  List<pkg.PlanEntry> get plan => thread.plan;
}

/// What a child's header says in one line: its source, state, how long it ran (or when it was last heard of) and that the person
/// cannot write to it.
String childLine(ChildView child, DateTime now, {String language = 'en'}) {
  final time = timeWord(child, now);
  return '${child.source} · ${child.wordIn(language)}${time == null ? '' : ' · $time'} · read only';
}

/// The tools a child's updates show it used, each once with how many times, in the order first used.
List<(String, int)> toolsOf(DelegateTask task) {
  final counts = <String, int>{};
  for (final update in task.updates) {
    if (update['sessionUpdate'] != 'tool_call') continue;
    final title = update['title'];
    if (title is String && title.trim().isNotEmpty) counts[title] = (counts[title] ?? 0) + 1;
  }
  return [for (final entry in counts.entries) (entry.key, entry.value)];
}

/// What the app knows of a child beyond its conversation, only as far as the host or the agent supplied it: the task it was given,
/// where it runs, the tools it used, the result it gave back and what went wrong. A part nobody supplied is not drawn. When not
/// [full] the conversation beside it already shows what the child did, so only what it cannot show is drawn: an error, and the task
/// and result of a child whose agent reports nothing else.
class ChildFacts extends StatelessWidget {
  const ChildFacts({super.key, required this.task, this.parent, this.full = false});

  final DelegateTask task;
  final bool full;

  /// The task that started it, when one did.
  final ChildView? parent;

  static const int toolsShown = 8;

  @override
  Widget build(BuildContext context) {
    final look = context.chatLook;
    final words = AppText.of(context);
    final muted = TextStyle(color: look.muted, fontSize: 13);
    final head = muted.copyWith(fontWeight: FontWeight.w600);
    final tools = toolsOf(task);
    final where = [
      if (task.source.isNotEmpty) 'Runs on ${task.source}',
      if (task.folder != null) 'in ${task.folder}',
      if (task.remote) 'on another machine',
      if (task.handed != null) 'given ${task.handed}',
      if (parent != null) 'started by ${parent!.title}' else if (task.native) "started by the conversation's agent",
    ].join(' ');
    Widget part(String label, Widget body, Key key) => Padding(
      key: key,
      padding: const EdgeInsets.only(bottom: 8),
      child: Column(crossAxisAlignment: CrossAxisAlignment.start, children: [Text(label, style: head), body]),
    );
    final failure = (task.phase == TaskPhase.failed || task.phase == TaskPhase.rejected) ? task.message : null;
    final bare = task.native && !task.reportsProgress;
    final parts = <Widget>[
      if (task.brief != null && (full || bare)) part(words('children.task'), Text(task.brief!, maxLines: 6, overflow: TextOverflow.ellipsis), const Key('child-task')),
      if (full && where.isNotEmpty) part('Context', Text(where, style: muted), const Key('child-context')),
      if (full && tools.isNotEmpty)
        part(
          'Tools',
          Text(
            [
              for (final (title, count) in tools.take(toolsShown)) count > 1 ? '$title ×$count' : title,
              if (tools.length > toolsShown) 'and ${tools.length - toolsShown} more',
            ].join(' · '),
            style: muted,
          ),
          const Key('child-tools'),
        ),
      if (task.result != null && (full || bare)) part(words('children.result'), Text(task.result!, maxLines: 12, overflow: TextOverflow.ellipsis), const Key('child-result')),
      if (full) part('Tokens', Text(tokensLine(task.usage), style: muted), const Key('child-tokens')),
      if (failure != null) part(words('children.error'), Text(failure, style: TextStyle(color: look.danger, fontSize: 13)), const Key('child-error')),
      if (bare) Text(words('children.no_progress'), key: const Key('child-not-reported'), style: muted),
    ];
    if (parts.isEmpty) return const SizedBox.shrink();
    return Padding(
      padding: const EdgeInsets.fromLTRB(16, 10, 16, 2),
      child: SingleChildScrollView(child: Column(crossAxisAlignment: CrossAxisAlignment.stretch, children: parts)),
    );
  }
}

/// A child's facts, its conversation through the transcript's widgets, and what it asks of the person while it waits. [thread] holds
/// what the child said; [scroll] keeps where the person read to.
class ChildThreadBody extends StatelessWidget {
  const ChildThreadBody({
    super.key,
    required this.store,
    required this.session,
    required this.task,
    required this.thread,
    this.parent,
    this.scroll,
    this.full = false,
    this.renderers = ChatRenderers.none,
    this.narrow = false,
  });

  final SessionStore store;
  final ChatSession session;
  final DelegateTask task;
  final DesktopChildThread thread;
  final ChildView? parent;
  final ScrollController? scroll;

  /// Whether to draw all the child's facts above its conversation.
  final bool full;
  final ChatRenderers renderers;
  final bool narrow;

  @override
  Widget build(BuildContext context) {
    final look = context.chatLook;
    thread.sync(task);
    final asking = session.pendingPermissions.where((question) => question.task?.id == task.id).isNotEmpty;
    final first = session.pendingPermissions.isEmpty ? null : session.pendingPermissions.first;
    return Column(children: [
      // The facts take what they need up to two fifths of the room, and scroll past it.
      Flexible(flex: 2, child: ChildFacts(task: task, parent: parent, full: full)),
      Expanded(
        flex: 3,
        // The thread's own selection area: a drag or Select all in it takes nothing of the screen around it.
        child: SelectionArea(
          child: ChatTranscript(
            key: ValueKey('thread-${task.id}'),
            entries: withAnswers(context, session, thread.entries, now: store.clock()),
            terminals: thread.terminals,
            plan: thread.plan,
            working: !task.phase.ended,
            controller: scroll,
            renderers: withWebPictures(renderers),
            narrow: narrow,
          ),
        ),
      ),
      if (asking && first?.task?.id == task.id)
        SessionPermissionCard(store: store, session: session)
      else if (asking)
        Padding(
          padding: const EdgeInsets.fromLTRB(16, 4, 16, 12),
          child: Text('It asks for your answer once the request ahead of it is answered.', style: TextStyle(color: look.muted, fontSize: 13)),
        ),
    ]);
  }
}

/// A child's conversation, to look at: its updates through the transcript's widgets, what it asks of the person while it waits,
/// Stop, and the way back to the conversation that handed it out. There is no composer: the person cannot write to it.
class ChildThreadView extends StatefulWidget {
  const ChildThreadView({
    super.key, required this.store, required this.session, required this.task, this.renderers = ChatRenderers.none, this.reader, this.narrow = false,
  });

  final SessionStore store;
  final ChatSession session;
  final DelegateTask task;
  final ChatRenderers renderers;

  /// Reads the child's replies aloud as they arrive while voice mode is on; null where nothing can be read aloud.
  final ReplyReader? reader;
  final bool narrow;

  @override
  State<ChildThreadView> createState() => _ChildThreadViewState();
}

class _ChildThreadViewState extends State<ChildThreadView> {
  late DesktopChildThread _thread = DesktopChildThread(widget.task);

  @override
  void initState() {
    super.initState();
    widget.store.addListener(_follow);
    // What the child already said is not read when it is opened; what comes after is.
    _follow();
  }

  @override
  void dispose() {
    widget.store.removeListener(_follow);
    super.dispose();
  }

  /// Voice mode hears the child's conversation as it grows, as it does the one the person started, and reads what is new.
  void _follow() {
    final reader = widget.reader;
    if (reader == null || !reader.voiceMode) return;
    _thread.sync(widget.task);
    followReplies(reader, 'child:${widget.task.id}', _thread.messages, working: !widget.task.phase.ended);
  }

  @override
  void didUpdateWidget(ChildThreadView oldWidget) {
    super.didUpdateWidget(oldWidget);
    if (oldWidget.store != widget.store) {
      oldWidget.store.removeListener(_follow);
      widget.store.addListener(_follow);
    }
    if (oldWidget.task.id != widget.task.id) {
      _thread = DesktopChildThread(widget.task);
      _follow();
    }
  }

  @override
  Widget build(BuildContext context) {
    final task = widget.task, session = widget.session, store = widget.store;
    final look = context.chatLook;
    final tree = sessionLineage(session);
    final child = tree[task.id] ?? ChildView.of(task);
    return Column(children: [
      Material(
        color: context.shellLook.bar,
        child: Padding(
          padding: const EdgeInsets.symmetric(horizontal: 12, vertical: 8),
          child: Row(children: [
            TextButton.icon(
              key: const Key('open-parent'),
              onPressed: () => store.closeChild(session),
              icon: const Icon(Icons.arrow_back, size: 18),
              label: const Text('Open parent'),
            ),
            const SizedBox(width: 8),
            SourceMark.provider(child.provider, size: 18),
            const SizedBox(width: 8),
            Expanded(
              child: Column(crossAxisAlignment: CrossAxisAlignment.start, children: [
                Text(child.title, maxLines: 1, overflow: TextOverflow.ellipsis, style: const TextStyle(fontSize: 17, fontWeight: FontWeight.w600)),
                Ticking(
                  active: child.live,
                  builder: (context) => Text(
                    childLine(child, store.clock(), language: AppText.of(context).language),
                    maxLines: 1,
                    overflow: TextOverflow.ellipsis,
                    style: TextStyle(color: stateColor(look, child), fontSize: 12),
                  ),
                ),
              ]),
            ),
            if (task.canStop)
              TextButton.icon(
                key: const Key('child-stop'),
                onPressed: () => store.stopTask(session, task.id),
                icon: const Icon(Icons.stop_circle_outlined, size: 18),
                label: const Text('Stop'),
              ),
          ]),
        ),
      ),
      Expanded(
        child: ChildThreadBody(
          store: store,
          session: session,
          task: task,
          thread: _thread,
          parent: child.parent == null ? null : tree[child.parent!],
          renderers: widget.renderers,
          narrow: widget.narrow,
        ),
      ),
    ]);
  }
}
