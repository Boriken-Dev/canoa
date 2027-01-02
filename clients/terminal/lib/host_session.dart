/// Opening the host's own sessions: the agents it offers, the ones it remembers for a folder, and one conversation.
library;

import 'dart:async';
import 'dart:io';

import 'package:caney_tui/caney_tui.dart' show disclose;
import 'package:canoa_client/accounts/account_models.dart'
    show accountMeta, machineLogin, modelMeta, profileMeta;
import 'package:canoa_client/acp/answers.dart';
import 'package:canoa_client/acp/client.dart' show AgentIdentity;
import 'package:canoa_client/acp/delegate.dart';
import 'package:canoa_client/acp/hub_wire.dart';
import 'package:canoa_client/acp/usage_wire.dart' show UsageWire;
import 'package:canoa_client/brand.dart';
import 'package:canoa_client/chat/session_options.dart'
    show OptionRole, optionIn;
import 'package:canoa_client/control/control_client.dart';
import 'package:canoa_client/control/host_link.dart';
import 'package:canoa_client/control/program_link.dart';
import 'package:canoa_client/roles/role_models.dart' show RoleServing;
import 'package:coqui_acp/coqui_acp.dart';
import 'package:coqui_acp_chat/coqui_acp_chat.dart' hide OptionRole, optionIn;

import 'chat.dart';
import 'subagents.dart';

/// One agent the host's configuration offers.
final class HostAgent {
  const HostAgent(this.name, this.title);

  final String name;
  final String title;
}

/// One earlier session of a folder, as the host lists it.
final class ListedSession {
  const ListedSession({
    required this.historyId,
    required this.sessionId,
    required this.entry,
    required this.title,
    required this.updated,
    required this.cwd,
  });

  /// The host's id for the row.
  final String historyId;

  /// The id the agent gave the session.
  final String sessionId;
  final String entry;
  final String title;
  final DateTime updated;
  final String cwd;

  /// Whether [id] is this row, by the host's id or the agent's.
  bool named(String id) => id == historyId || id == sessionId;
}

/// Wraps [AcpChatConnection] with [UsageWire] and [AgentIdentity] so live usage updates reach [ChatSession].
/// The store takes a question only from the connection its session is attached to, so a decider names this one, never [inner].
final class HostedChatConnection extends ChatConnection {
  HostedChatConnection(this.inner, this.identity, this.usage);

  final AcpChatConnection inner;
  final AgentIdentity identity;
  final UsageWire usage;

  AcpClient get client => inner.client;

  @override
  Stream<AcpSessionUpdate> get updates => inner.updates;
  @override
  Stream<AcpEvent> get events => inner.events;
  @override
  bool get isClosed => inner.isClosed;
  @override
  int? get protocolVersion => inner.protocolVersion;

  @override
  Future<String?> prompt(
    String sessionId,
    String text, {
    List<AcpAttachment> attachments = const [],
  }) => inner.prompt(sessionId, text, attachments: attachments);

  @override
  Future<void> cancel(String sessionId) => inner.cancel(sessionId);

  @override
  Stream<AcpSteered> get steered => inner.steered;
  @override
  bool canSteer(String sessionId) => inner.canSteer(sessionId);
  @override
  Future<void> steer(
    String sessionId,
    String id,
    String text, {
    List<AcpAttachment> attachments = const [],
  }) => inner.steer(sessionId, id, text, attachments: attachments);

  @override
  Future<void> setMode(String sessionId, String modeId) =>
      inner.setMode(sessionId, modeId);

  @override
  Future<Map<String, dynamic>> setConfigOption(
    String sessionId,
    String configId,
    String value,
  ) => inner.setConfigOption(sessionId, configId, value);

  @override
  bool get reportsUsage => identity.usage != null;
  @override
  Stream<UsageNotice> get usageNotices => usage.notices;
  @override
  Future<UsageReport?> fetchUsage({String? sessionId}) =>
      reportsUsage ? usage.fetch(sessionId: sessionId) : Future.value();

  @override
  Future<void> close() async {
    try {
      await inner.close();
    } finally {
      usage.close();
    }
  }
}

/// A conversation on a link, and the control stream beside it.
final class LinkedChat {
  LinkedChat(
    this.link,
    this.control,
    this.store,
    this.session,
    this.connection,
    this.hub,
    this._entry,
    this.subagents,
    this._delegate,
    this._taskEvents,
    this._toolUpdates, {
    this.account,
    this.roleServing,
  });

  final ProgramLink link;
  final ControlClient control;
  final ChatStore store;
  final ChatSession session;
  HostedChatConnection connection;
  HubWire hub;
  HostLink _entry;
  final Subagents subagents;
  DelegateWire _delegate;
  StreamSubscription<DelegateNotice> _taskEvents;
  StreamSubscription<AcpSessionUpdate> _toolUpdates;

  /// The account this conversation runs on (from `initialize`'s `_meta` or explicit choice); null for default/machine login.
  String? account;

  /// Which role serves this conversation, when started on or restored from a role.
  RoleServing? roleServing;

  AgentIdentity get identity => connection.identity;
  bool get canReopen =>
      identity.reopenBy != null && connection.client.canReopenSessions;

  /// A shared conversation needs an explicit end. An unshared one ends with its stream.
  Future<void> endSession() async {
    if (hub.shared && session.status != ChatStatus.disconnected) {
      await connection.client.closeSession(session.sessionId!);
    }
  }

  /// Closes the current agent connection and stream without disposing [store] or [session].
  Future<void> closeConnection() async {
    await _taskEvents.cancel();
    await _toolUpdates.cancel();
    _delegate.close();
    hub.close();
    await connection.close();
    await _entry.close();
  }

  /// Reconnects this conversation to [entry] and reopens [sessionId] (for switching account or following `roles/moved`).
  Future<void> reconnect({
    required String entry,
    required String sessionId,
    String? account,
    String? model,
    String? effort,
    String? profile,
    bool closeOld = true,
  }) async {
    final cwd = session.cwd ?? Directory.current.absolute.path;
    final spoken = [
      for (final m in session.messages)
        if ((m.role == MessageRole.user || m.role == MessageRole.agent) &&
            m.tool == null)
          (role: m.role, text: m.text),
    ];
    final raw = await link.open(entry, another: true);
    final nextHub = HubWire(device: const AnswerDevice('app'));
    final meta = _initializeMeta(
      account: account,
      model: model,
      profile: profile,
    );
    final nextIdentity = AgentIdentity();
    final nextUsage = UsageWire(raw.send, initializeMeta: meta);
    final nextDelegate = DelegateWire(raw.send, optIn: true);
    final incoming = StreamController<String>();
    raw.messages.listen(
      (message) {
        if (!incoming.isClosed && !nextDelegate.takes(message)) {
          incoming.add(
            nextUsage.incoming(nextHub.incoming(nextIdentity.inspect(message))),
          );
        }
      },
      onError: (Object error, StackTrace stack) {
        if (!incoming.isClosed) incoming.addError(error, stack);
      },
      onDone: () {
        nextDelegate.close();
        if (!incoming.isClosed) unawaited(incoming.close());
      },
    );
    late final HostedChatConnection nextConnection;
    nextConnection = HostedChatConnection(
      AcpChatConnection(
        AcpClient(
          incoming: incoming.stream,
          send: (message) => raw.send(
            nextDelegate.outgoing(
              nextUsage.outgoing(nextHub.outgoing(message)),
            ),
          ),
          clientName: Brand.shortName,
          requestTimeout: const Duration(seconds: 90),
          decider: (request) =>
              store.askPermission(visibleRequest(request), nextConnection),
          textFlush: 1,
        ),
      ),
      nextIdentity,
      nextUsage,
    );
    final nextTaskEvents = nextDelegate.events.listen((notice) {
      if (notice['sessionId'] == session.sessionId &&
          subagents.tasks.apply(notice, at: DateTime.now())) {
        subagents.withdrawEnded();
        session.notifyListeners();
      }
    });
    final nextToolUpdates = nextConnection.client.updates.listen((update) {
      final map = update.raw;
      final call = map['toolCallId'];
      final args = map['rawInput'];
      if (map['sessionUpdate'] != 'tool_call' ||
          call is! String ||
          args is! Map) {
        return;
      }
      if (args['task'] case final String brief) {
        subagents.noteBrief(call, brief);
      }
    });
    try {
      await nextConnection.client.initialize();
      session
        ..agent = entry
        ..sessionId = sessionId
        ..attach(nextConnection);
      await session.reopen(() async {
        nextHub.arm(sessionId);
        final opened = await nextConnection.client.reopenSession(
          sessionId,
          cwd: cwd,
        );
        if (opened.replayed || session.messages.isNotEmpty) {
          return AcpOpenedSession(opened.id, opened.raw, replayed: true);
        }
        return opened;
      });
      final nowSpoken = session.messages
          .where(
            (m) =>
                (m.role == MessageRole.user || m.role == MessageRole.agent) &&
                m.tool == null,
          )
          .length;
      if (nowSpoken < spoken.length) {
        session.removeMessages(
          (m) =>
              (m.role == MessageRole.user || m.role == MessageRole.agent) &&
              m.tool == null,
        );
        for (final each in spoken) {
          session.addMessage(each.role, each.text);
        }
      }
      await _applyMemberOptions(session, model: model, effort: effort);
      session.permissionMeta = (request, decision, by) => nextHub.answerMeta();
      if (closeOld) await closeConnection();
      connection = nextConnection;
      hub = nextHub;
      _entry = raw;
      _delegate = nextDelegate;
      _taskEvents = nextTaskEvents;
      _toolUpdates = nextToolUpdates;
      this.account =
          nextIdentity.ranOnAccount ??
          (account == machineLogin ? null : account);
    } on Object {
      await nextTaskEvents.cancel();
      await nextToolUpdates.cancel();
      nextDelegate.close();
      nextHub.close();
      await nextConnection.close();
      await raw.close();
      rethrow;
    }
  }

  /// Closes this conversation and leaves the control stream open for the next one.
  Future<void> releaseSession() async {
    await closeConnection();
    store.dispose();
  }

  Future<void> close() async {
    await releaseSession();
    await control.close();
  }
}

/// [named], or the program beside [beside] (this executable's folder), or [Brand.program] on `PATH`.
String hostProgram({String? named, String? beside}) {
  if (named != null && named.isNotEmpty) return named;
  final folder = beside ?? File(Platform.resolvedExecutable).parent.path;
  final suffix = Platform.isWindows ? '.exe' : '';
  final file = File('$folder${Platform.pathSeparator}${Brand.program}$suffix');
  if (file.existsSync()) return file.path;
  return Brand.program;
}

/// Whether [a] and [b] are the same folder. Windows ignores case and the separator.
bool sameFolder(String a, String b) {
  String plain(String path) {
    final absolute = Directory(path).absolute.path;
    final trimmed =
        absolute.endsWith(Platform.pathSeparator) && absolute.length > 1
        ? absolute.substring(0, absolute.length - 1)
        : absolute;
    return Platform.isWindows ? trimmed.toLowerCase() : trimmed;
  }

  return plain(a) == plain(b);
}

/// The agent to open without a list: the named one, the only one, or the one this folder last used.
///
/// Null means the person chooses. A [named] agent that is not offered is also null: the caller tells them it is missing
/// when [named] was set.
HostAgent? agentToOpen(
  List<HostAgent> agents, {
  String? named,
  HostAgent? remembered,
}) {
  if (named != null) {
    for (final agent in agents) {
      if (agent.name == named) return agent;
    }
    return null;
  }
  if (agents.length == 1) return agents.single;
  return remembered;
}

/// The newest offered agent among [sessions], which are newest first.
HostAgent? rememberedAgent(
  List<HostAgent> agents,
  List<ListedSession> sessions,
) {
  for (final session in sessions) {
    for (final agent in agents) {
      if (agent.name == session.entry) return agent;
    }
  }
  return null;
}

/// The agents `[host.agents]` names, from `config/get`.
Future<List<HostAgent>> readAgents(ControlClient control) async {
  final result = await control.call('config/get', {'section': 'host'});
  if (result is! Map) return const [];
  final value = result['value'];
  if (value is! Map) return const [];
  final agents = value['agents'];
  if (agents is! Map) return const [];
  final listed = <HostAgent>[];
  for (final MapEntry(:key, :value) in agents.entries) {
    if (key is! String || key.isEmpty) continue;
    final title =
        value is Map &&
            value['title'] is String &&
            (value['title'] as String).trim().isNotEmpty
        ? (value['title'] as String).trim()
        : key;
    listed.add(HostAgent(key, title));
  }
  listed.sort((a, b) => a.title.toLowerCase().compareTo(b.title.toLowerCase()));
  return listed;
}

/// Earlier sessions whose folder is [cwd], newest first. The host's pages are filtered here: its text filter matches titles.
/// With [enough], reading stops at the first session it holds for.
Future<List<ListedSession>> readSessions(
  ControlClient control,
  String cwd, {
  bool Function(ListedSession session)? enough,
}) async {
  final found = <ListedSession>[];
  String? after;
  for (var page = 0; page < 10; page++) {
    final result = await control.call('history/sessions', {
      'limit': 200,
      if (after != null) 'after': after,
    });
    if (result is! Map) break;
    final sessions = result['sessions'];
    if (sessions is! List || sessions.isEmpty) break;
    for (final row in sessions) {
      if (row is! Map) continue;
      final folder = row['cwd'];
      final sessionId = row['session'];
      final entry = row['entry'];
      if (folder is! String ||
          sessionId is! String ||
          sessionId.isEmpty ||
          entry is! String)
        continue;
      if (!sameFolder(folder, cwd)) continue;
      final updated = row['updated'];
      final title = row['title'];
      found.add(
        ListedSession(
          historyId: row['id'] is String ? row['id'] as String : sessionId,
          sessionId: sessionId,
          entry: entry,
          title: title is String ? title : '',
          updated: DateTime.fromMillisecondsSinceEpoch(
            updated is int ? updated : 0,
          ),
          cwd: folder,
        ),
      );
      if (enough != null && enough(found.last)) return found;
    }
    final next = result['next'];
    if (next is! String || next.isEmpty) break;
    after = next;
  }
  return found;
}

/// A short local time, `2026-01-01 09:05`.
String shortWhen(DateTime time) {
  final local = time.toLocal();
  String two(int n) => n.toString().padLeft(2, '0');
  return '${local.year}-${two(local.month)}-${two(local.day)} ${two(local.hour)}:${two(local.minute)}';
}

/// One line of a session in the list: its title and when it was updated.
String sessionLabel(ListedSession session) {
  final title = session.title.trim().isEmpty
      ? tr('untitled')
      : disclose(session.title);
  return '$title  ·  ${shortWhen(session.updated)}';
}

/// Starts [program] as `link` and opens `@control`.
Future<({ProgramLink link, ControlClient control})> openControl(
  String program, {
  String? workingDirectory,
  Map<String, String>? environment,
  bool includeParentEnvironment = true,
  List<String> arguments = const ['link'],
  String? language,
}) async {
  final link = await ProgramLink.start(
    program,
    arguments: arguments,
    workingDirectory: workingDirectory,
    environment: environment,
    includeParentEnvironment: includeParentEnvironment,
    language: language,
  );
  try {
    final stream = await link.open('@control');
    return (
      link: link,
      control: ControlClient(
        stream,
        timeout: const Duration(seconds: 90),
        language: () => language ?? '',
      ),
    );
  } on Object {
    await link.close();
    rethrow;
  }
}

Map<String, Object?> _initializeMeta({
  String? account,
  String? model,
  String? profile,
}) => {
  if (account != null) accountMeta: account == machineLogin ? null : account,
  if (model != null) modelMeta: model,
  if (profile != null) profileMeta: profile,
};

Future<void> _applyMemberOptions(
  ChatSession session, {
  String? model,
  String? effort,
}) async {
  for (final (role, wanted) in [
    (OptionRole.model, model),
    (OptionRole.effort, effort),
  ]) {
    if (wanted == null || wanted.isEmpty) continue;
    final option = optionIn(session.options, role);
    if (option != null &&
        option.current != wanted &&
        option.choices.any((c) => c.value == wanted)) {
      try {
        await session.choose(option, wanted);
      } on Object {
        // Leave the option as the agent opened it if the choice is rejected.
      }
    }
  }
}

/// Opens [entry] on [link]: a new session in [cwd], or [resumeId] when one is given.
Future<LinkedChat> openEntry({
  required ProgramLink link,
  required ControlClient control,
  required String entry,
  required String cwd,
  String? resumeId,
  String title = '',
  String? account,
  String? model,
  String? effort,
  String? profile,
  RoleServing? roleServing,
}) async {
  final raw = await link.open(entry, another: true);
  final hub = HubWire(device: const AnswerDevice('app'));
  try {
    return await _open(
      link,
      control,
      raw,
      hub,
      entry,
      cwd,
      resumeId,
      title,
      account: account,
      model: model,
      effort: effort,
      profile: profile,
      roleServing: roleServing,
    );
  } on Object {
    hub.close();
    await raw.close();
    rethrow;
  }
}

Future<LinkedChat> _open(
  ProgramLink link,
  ControlClient control,
  HostLink raw,
  HubWire hub,
  String entry,
  String cwd,
  String? resumeId,
  String title, {
  String? account,
  String? model,
  String? effort,
  String? profile,
  RoleServing? roleServing,
}) async {
  final incoming = StreamController<String>();
  final identity = AgentIdentity();
  final usage = UsageWire(
    raw.send,
    initializeMeta: _initializeMeta(
      account: account,
      model: model,
      profile: profile,
    ),
  );
  final delegate = DelegateWire(raw.send, optIn: true);
  raw.messages.listen(
    (message) {
      if (!incoming.isClosed && !delegate.takes(message)) {
        incoming.add(usage.incoming(hub.incoming(identity.inspect(message))));
      }
    },
    onError: (Object error, StackTrace stack) {
      if (!incoming.isClosed) incoming.addError(error, stack);
    },
    onDone: () {
      delegate.close();
      if (!incoming.isClosed) unawaited(incoming.close());
    },
  );
  final store = ChatStore();
  late final HostedChatConnection connection;
  connection = HostedChatConnection(
    AcpChatConnection(
      AcpClient(
        incoming: incoming.stream,
        send: (message) =>
            raw.send(delegate.outgoing(usage.outgoing(hub.outgoing(message)))),
        clientName: Brand.shortName,
        requestTimeout: const Duration(seconds: 90),
        decider: (request) =>
            store.askPermission(visibleRequest(request), connection),
        textFlush: 1,
      ),
    ),
    identity,
    usage,
  );
  Subagents? children;
  final pendingTasks = <DelegateNotice>[];
  void applyTask(DelegateNotice notice) {
    final view = children;
    if (view == null) {
      pendingTasks.add(notice);
      return;
    }
    if (notice['sessionId'] == view.session.sessionId &&
        view.tasks.apply(notice, at: DateTime.now())) {
      view.withdrawEnded();
      view.session.notifyListeners();
    }
  }

  final taskEvents = delegate.events.listen(applyTask);
  final briefs = <String, String>{};
  final toolUpdates = connection.client.updates.listen((update) {
    final raw = update.raw;
    final call = raw['toolCallId'];
    final args = raw['rawInput'];
    if (raw['sessionUpdate'] != 'tool_call' || call is! String || args is! Map)
      return;
    final brief = args['task'];
    if (brief is! String) return;
    if (children case final view?) {
      view.noteBrief(call, brief);
    } else {
      if (briefs.length >= maxTasks) briefs.remove(briefs.keys.first);
      briefs[call] = brief;
    }
  });
  try {
    await connection.client.initialize();
    final ChatSession session;
    if (resumeId == null) {
      final pending = <AcpSessionUpdate>[];
      final heard = connection.client.updates.listen(pending.add);
      final opened = await connection.client.openSession(cwd: cwd);
      await heard.cancel();
      session =
          store.add(title: title, agent: entry, sessionId: opened.id, cwd: cwd)
            ..applyOpened(opened)
            ..attach(connection);
      for (final update in pending) {
        if (update.sessionId == opened.id) session.apply(update);
      }
    } else {
      session = store.add(
        title: title,
        agent: entry,
        sessionId: resumeId,
        cwd: cwd,
      )..attach(connection);
      await session.reopen(() async {
        // The host offers resume, so the client asks for that. The hub replays the conversation as
        // updates before the answer, which that request does not say. Asking to load replays from the start.
        hub.arm(resumeId);
        final opened = await connection.client.reopenSession(
          resumeId,
          cwd: cwd,
        );
        if (opened.replayed || session.messages.isNotEmpty) {
          return AcpOpenedSession(opened.id, opened.raw, replayed: true);
        }
        return opened;
      });
    }
    await _applyMemberOptions(session, model: model, effort: effort);
    session.permissionMeta = (request, decision, by) => hub.answerMeta();
    final subagents = children = Subagents(
      session,
      stop: (id) => delegate.stop(session.sessionId!, taskId: id),
      history: (id) => delegate.history(session.sessionId!, id),
    );
    briefs.forEach(subagents.noteBrief);
    for (final notice in pendingTasks) {
      applyTask(notice);
    }
    pendingTasks.clear();
    return LinkedChat(
      link,
      control,
      store,
      session,
      connection,
      hub,
      raw,
      subagents,
      delegate,
      taskEvents,
      toolUpdates,
      account:
          identity.ranOnAccount ?? (account == machineLogin ? null : account),
      roleServing: roleServing,
    );
  } on Object {
    await taskEvents.cancel();
    await toolUpdates.cancel();
    delegate.close();
    await connection.close();
    store.dispose();
    rethrow;
  }
}

/// The paths `fs/mentions` lists under [folder], relative, a folder ending in `/`. Empty when that is not a folder.
Future<List<String>> mentionPaths(ControlClient control, String folder) async {
  try {
    final result = await control.call('fs/mentions', {
      'path': folder,
      'max_entries': 2000,
    });
    if (result is! Map) return const [];
    final entries = result['entries'];
    if (entries is! List) return const [];
    return [
      for (final entry in entries)
        if (entry is String) entry,
    ];
  } on ControlFailed {
    return const [];
  }
}

/// Closes a permission another window answered, and says so through [say]. One answered here is already settled, so it is not said again.
StreamSubscription<HubEvent> watchAnswers(
  LinkedChat chat,
  void Function(String line) say,
) {
  return chat.hub.events.listen((event) {
    final String? tool = switch (event) {
      HubClosed(:final toolCallId) => toolCallId,
      HubApproved(:final toolCallId) => toolCallId,
      _ => null,
    };
    if (event is! HubClosed && event is! HubApproved) return;
    final pending = chat.session.pendingPermissions;
    PermissionQuestion? question;
    if (tool != null) {
      for (final one in pending) {
        if (one.toolCallId == tool) {
          question = one;
          break;
        }
      }
    } else if (pending.length == 1) {
      question = pending.single;
    }
    if (question != null &&
        chat.session.withdraw(question, Withdrawal.elsewhere)) {
      say(tr('elsewhere'));
    }
  });
}
