import 'package:canoa_client/acp/child_thread.dart';
import 'package:canoa_client/acp/child_view.dart';
import 'package:canoa_client/acp/delegate.dart';
import 'package:caney_core/chords.dart';
import 'package:caney_tui/caney_tui.dart';
import 'package:coqui_acp/coqui_acp.dart';
import 'package:coqui_acp_chat/coqui_acp_chat.dart' hide Choice;

import 'chat.dart' show markdown, tr;

/// The children of one conversation and the terminal's reader for them.
final class Subagents implements PermissionPolicy {
  Subagents(this.session, {this.stop, this.history}) {
    session.permissionPolicy ??= this;
  }

  final ChatSession session;
  final Future<bool> Function(String id)? stop;
  final Future<List<Map<String, Object?>>?> Function(String id)? history;
  final tasks = DelegateTasks();
  final _briefs = <String, String>{};
  final _written = <String, bool>{};
  final _anchors = <String, ChatMessage>{};
  PickList<String>? _picker;
  List<String> _numbers = [];
  String? _detail;
  ChildThread? _thread;
  int _offset = 0;

  bool get open => _picker != null;
  bool get needsYou => tasks.live.any((task) => task.phase.waitingOnPerson);

  @override
  Future<void> prepare(AcpPermissionRequest request) async {}

  @override
  PermissionReview review(
    AcpPermissionRequest request, {
    required bool forPerson,
  }) {
    final id = permissionTaskId(request);
    final metadata = request.meta?[delegateMeta];
    final task = id == null ? null : tasks[id];
    if (id == null || (metadata is! Map && task == null)) {
      return PermissionReview(forPerson: forPerson);
    }
    return PermissionReview(
      ownCall: false,
      forPerson: forPerson || task?.canStop != true || task!.remote,
      hostData: (
        id: id,
        title: metadata is Map && metadata['title'] is String
            ? metadata['title'] as String
            : id,
      ),
    );
  }

  @override
  PermissionAnswer? answer(
    AcpPermissionRequest request,
    PermissionReview review,
  ) => null;

  String? _questionId(PermissionQuestion question) =>
      switch (question.hostData) {
        (id: final String id, title: String _) => id,
        _ => question.child == null ? null : 'native:${question.child!.id}',
      };

  String? questionTask(PermissionQuestion question) {
    final id = _questionId(question);
    return tasks[id ?? '']?.title ??
        switch (question.hostData) {
          (id: String _, title: final String title) => title,
          _ => question.child?.title ?? id,
        };
  }

  void noteBrief(String call, String task) {
    if (_briefs.length >= maxTasks) _briefs.remove(_briefs.keys.first);
    _briefs[call] = task;
  }

  void sync(DateTime now) {
    tasks.syncNative(session.children, now, session.agent);
    if (session.status == ChatStatus.disconnected) tasks.cancelLive(now);
  }

  /// Retire a question when its task ends, even when the host gave up waiting.
  void withdrawEnded() {
    for (final question in [...session.pendingPermissions]) {
      if (tasks[_questionId(question) ?? '']?.phase.ended == true) {
        session.withdraw(question, Withdrawal.agent);
      }
    }
  }

  Lineage get tree => Lineage.of(
    tasks,
    attentionFirst: true,
    asking: {
      for (final question in session.pendingPermissions)
        if (_questionId(question) case final id?) id: question.title,
    },
  );

  /// The tool call that started a child is its place in the parent transcript.
  /// Some agents only send task events, so use the last visible parent line then.
  Map<ChatMessage?, List<ChildView>> rows(List<ChatMessage> messages) {
    if (tasks.isEmpty) return {};
    final lineage = tree;
    final calls = <String, ChatMessage>{};
    ChatMessage? currentCall;
    for (final message in messages) {
      if (message.role == MessageRole.user) currentCall = null;
      final tool = message.tool;
      if (tool == null) continue;
      if (tasks.nativeOf(tool.id) case final native?)
        calls[native.id] = message;
      if (!isDelegationCall(tool)) continue;
      if (tool.title.contains('delegate_task')) currentCall = message;
      for (final id in delegationIds(tool)) {
        calls.putIfAbsent(id, () => message);
      }
    }
    final rows = <ChatMessage?, List<ChildView>>{};
    for (final task in tasks.all) {
      final child = lineage[task.id]!;
      final exact = calls[task.id];
      if (exact?.tool case final tool?) {
        task.brief ??= _briefs[tool.id];
      }
      final anchor =
          _anchors[task.id] ??
          exact ??
          (task.native ? null : currentCall) ??
          messages.lastOrNull;
      if (anchor != null) _anchors[task.id] = anchor;
      if (anchor == null || !messages.contains(anchor)) {
        (rows[null] ??= []).add(child);
      } else {
        (rows[anchor] ??= []).add(child);
      }
    }
    _anchors.removeWhere((id, _) => tasks[id] == null);
    return rows;
  }

  String label(
    ChildView child,
    DateTime now, {
    bool inTree = false,
    bool starting = false,
  }) {
    final task = tasks[child.id]!;
    final age = child.elapsedAt(now);
    return [
      '${inTree ? '  ' * child.depth : ''}${disclose(child.title)}',
      if (child.source.isNotEmpty) disclose(child.source),
      if (task.model case final model? when model != child.source)
        disclose(model),
      tr(starting ? 'children.state.starting' : child.wordKey),
      if (age != null && !starting) _time(age),
      if (!starting && child.failed)
        if (child.message case final why?) oneRow(disclose(why), 240),
      if (inTree && child.native && child.live)
        tr('children.stop.native_short'),
    ].join(' · ');
  }

  static String _time(Duration age) {
    final seconds = age.inSeconds;
    if (seconds < 60) return '${seconds}s';
    if (seconds < 3600) return '${seconds ~/ 60}m ${seconds % 60}s';
    return '${seconds ~/ 3600}h ${seconds ~/ 60 % 60}m';
  }

  Iterable<Line> plainRows(DateTime now) sync* {
    _written.removeWhere((id, _) => tasks[id] == null);
    for (final child in tree.views) {
      if (!_written.containsKey(child.id)) {
        _written[child.id] = false;
        yield [Span(label(child, now, starting: true))];
      }
      if (!child.live && !_written[child.id]!) {
        _written[child.id] = true;
        yield [Span(label(child, now))];
      }
    }
  }

  List<PickItem<String>> _items(DateTime now) => [
    for (final child in tree.views)
      PickItem(child.id, label: label(child, now, inTree: true)),
  ];

  void show(List<Line> output, DateTime now, {required bool plain}) {
    final items = _items(now);
    if (items.isEmpty) {
      output.add([Span(tr('children.empty'))]);
    } else if (plain) {
      _numbers = items.map((item) => item.value).toList();
      output.add([Span(tr('children.title'), Style.bold)]);
      output.addAll(
        NumberedList(
          items,
          again: tr('pick_again'),
          rows: maxTasks,
        ).unwritten(),
      );
    } else {
      _picker = PickList(items);
    }
  }

  Future<void> readNumber(
    String number,
    List<Line> output,
    DateTime now,
    Iterable<Line> Function(ChatMessage) message,
  ) async {
    if (_numbers.isEmpty)
      _numbers = tree.views.map((child) => child.id).toList();
    final index = (int.tryParse(number) ?? 0) - 1;
    final id = index >= 0 && index < _numbers.length ? _numbers[index] : null;
    final task = id == null ? null : tasks[id];
    if (task == null) {
      output.add([Span(tr('pick_again'))]);
      return;
    }
    await _backfill(task);
    output.addAll(
      _details(
        tree[task.id] ?? ChildView.of(task),
        task,
        ChildThread(task),
        now,
        message,
      ),
    );
  }

  Future<void> _backfill(DelegateTask task) async {
    if (task.native || task.updates.isNotEmpty) return;
    if (await history?.call(task.id) case final kept?)
      tasks.backfill(task.id, kept);
  }

  void back() {
    if (_detail != null) {
      _detail = null;
      _thread = null;
    } else {
      _picker = null;
    }
  }

  Future<void> press(Stroke stroke, List<Line> output) async {
    if (stroke.pasted) return;
    final picker = _picker!;
    if (_detail != null) {
      if (stroke.chord == const Chord('Up') && _offset > 0) _offset--;
      if (stroke.chord == const Chord('Down')) _offset++;
      return;
    }
    final key = stroke.text.toLowerCase();
    if (stroke.chord == null && (key == 's' || key == 't')) {
      final task = tasks[picker.marked?.value ?? ''];
      if (task == null || stop == null || !task.canStop) return;
      final targets = [if (key == 't') ...tasks.descendantsOf(task.id), task];
      for (final target in targets.where((each) => each.canStop)) {
        if (await stop!(target.id)) {
          tasks.cancelOne(target.id, DateTime.now());
          withdrawEnded();
        } else if (target.canStop) {
          output.add([
            Span(
              tr('children.stop.unconfirmed', {
                'child': disclose(target.title),
              }),
            ),
          ]);
        }
      }
      return;
    }
    if (picker.press(stroke)?.value case final id?) {
      final task = tasks[id];
      if (task == null) return;
      _detail = id;
      _offset = 0;
      _thread = ChildThread(task);
      await _backfill(task);
    }
  }

  void draw(
    List<Line> live,
    TerminalSize size,
    DateTime now,
    Iterable<Line> Function(ChatMessage) message,
  ) {
    if (_detail case final id? when tasks[id] != null) {
      final detail = _details(
        tree[id]!,
        tasks[id]!,
        _thread!,
        now,
        message,
      ).toList();
      final rows = (size.rows - 4).clamp(1, size.rows);
      _offset = _offset.clamp(
        0,
        detail.length > rows ? detail.length - rows : 0,
      );
      live.addAll(detail.skip(_offset).take(rows));
      live.add([
        Span(oneRow(tr('children.detail_keys'), size.columns), Style.dim),
      ]);
      return;
    }
    final picker = _picker!;
    picker.items = _items(now);
    live.add([Span(tr('children.title'), Style.bold)]);
    live.addAll(
      picker.lines(
        columns: size.columns,
        rows: (size.rows - 5).clamp(1, size.rows),
      ),
    );
    final selected = tasks[picker.marked?.value ?? ''];
    if (selected != null && selected.native && !selected.phase.ended) {
      live.add([Span(tr('children.stop.native'), Style.dim)]);
    } else if (selected?.canStop == true && stop != null) {
      live.add([Span(oneRow(tr('children.keys'), size.columns), Style.dim)]);
    }
  }

  Iterable<Line> _details(
    ChildView child,
    DelegateTask task,
    ChildThread thread,
    DateTime now,
    Iterable<Line> Function(ChatMessage) message,
  ) sync* {
    yield [Span(label(child, now), Style.bold)];
    if (task.brief case final brief?) {
      yield [Span(tr('children.task'), Style.bold)];
      yield* markdown(brief);
    }
    if (!task.reportsProgress)
      yield [Span(tr('children.no_progress'), Style.dim)];
    thread.sync(task);
    for (final entry in thread.messages) {
      yield* message(entry);
    }
    final result = child.failed ? child.message ?? task.result : task.result;
    if (result != null) {
      yield [
        Span(
          tr(child.failed ? 'children.error' : 'children.result'),
          Style.bold,
        ),
      ];
      yield* markdown(result);
    }
  }
}
