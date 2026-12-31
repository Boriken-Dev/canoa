import 'dart:async';

import 'package:flutter/foundation.dart';

import '../desktop/control_client.dart' show hostWords;
import '../session_store.dart' show ChatSession;
import 'memories.dart';

/// Asks the host a control method and gives its answer; a refusal is thrown.
typedef AssistantCall = Future<Object?> Function(String method, Map<String, Object?> params);

/// What `assistant/info` says: whether the host has an assistant (a `[host.assistant]` table), and the source and preset it is set to.
final class AssistantInfo {
  const AssistantInfo({this.configured = false, this.source, this.preset});

  /// A host with no assistant, or one that could not be asked.
  static const none = AssistantInfo();

  final bool configured;
  final String? source, preset;

  static AssistantInfo parse(Object? json) {
    if (json is! Map) return none;
    String? text(String key) => json[key] is String && (json[key] as String).isNotEmpty ? json[key] as String : null;
    return AssistantInfo(configured: json['configured'] == true, source: text('source'), preset: text('preset'));
  }

  @override
  bool operator ==(Object other) => other is AssistantInfo && other.configured == configured && other.source == source && other.preset == preset;

  @override
  int get hashCode => Object.hash(configured, source, preset);
}

/// What `assistant/open` answers: the assistant's session, made when it did not exist, and the source and preset it runs as.
final class AssistantOpened {
  const AssistantOpened({required this.sessionId, required this.created, required this.source, required this.cwd, this.preset});

  final String sessionId;
  final bool created;

  /// The assistant's working folder, which an attach names again.
  final String cwd;

  /// The `[host.agents.NAME]` entry whose agent runs it.
  final String source;
  final String? preset;

  static AssistantOpened? parse(Object? json) {
    if (json is! Map) return null;
    final session = json['session_id'], source = json['source'], cwd = json['cwd'];
    if (session is! String || session.isEmpty || source is! String || source.isEmpty || cwd is! String) return null;
    return AssistantOpened(
      sessionId: session,
      created: json['created'] == true,
      source: source,
      cwd: cwd,
      preset: json['preset'] is String && (json['preset'] as String).isNotEmpty ? json['preset'] as String : null,
    );
  }
}

/// The assistant as the app holds it: whether the host has one (which decides whether the rail has its button and the shortcut does
/// anything), whether its panel is shown, and the session the panel draws. The session is an ordinary shared session of the store,
/// attached as any shared session is; this only asks the host which one it is.
final class AssistantController extends ChangeNotifier {
  AssistantController(this._call, {required this.attach, required this.widen, this.isOpen = _always, this.reconnected});

  static bool _always(ChatSession _) => true;

  final AssistantCall _call;

  /// Fires when the link to the host was made again.
  final Stream<void>? reconnected;

  /// Attaches the app to the session `assistant/open` named, without choosing it in the list, and gives it.
  final Future<ChatSession> Function(AssistantOpened opened) attach;

  /// Shows [session] in the centre of the app, in place of the panel.
  final void Function(ChatSession session) widen;

  /// Whether the store still holds [session]: one that was closed is attached again.
  final bool Function(ChatSession session) isOpen;

  AssistantInfo _info = AssistantInfo.none;
  bool _shown = false, _opening = false, _disposed = false;
  String? _problem;
  ChatSession? _session;

  /// The person's memories, asked of the same host the assistant runs on.
  MemoryClient get memories => MemoryClient(_call, reconnected: reconnected);

  AssistantInfo get info => _info;
  bool get configured => _info.configured;

  /// Whether the panel is up.
  bool get shown => _shown && configured;

  /// Whether the host is being asked for the session, or the app is attaching to it.
  bool get opening => _opening;

  /// Why the session could not be opened, in the host's words; null when it could or has not been asked.
  String? get problem => _problem;

  /// The conversation the panel draws, once attached.
  ChatSession? get session => _session;

  /// Asks the host whether it has an assistant. A host that cannot be asked, or does not know the method, has none.
  Future<void> refresh() async {
    AssistantInfo asked;
    try {
      asked = AssistantInfo.parse(await _call('assistant/info', const {}));
    } on Object {
      asked = AssistantInfo.none;
    }
    if (_disposed || asked == _info) return;
    _info = asked;
    if (!asked.configured) {
      _shown = false;
      _session = null;
    }
    notifyListeners();
  }

  /// Shows the panel, or hides it when it is up.
  Future<void> toggle() => shown ? Future.sync(hide) : show();

  /// Shows the panel, opening the assistant's session first when this app has not.
  Future<void> show() async {
    if (!configured) return;
    _shown = true;
    notifyListeners();
    final held = _session;
    if (held != null && isOpen(held)) return;
    await _open();
  }

  /// Hides the panel; the conversation goes on in the store.
  void hide() {
    if (!_shown) return;
    _shown = false;
    notifyListeners();
  }

  /// Asks again after a refusal.
  Future<void> retry() => _open();

  /// Moves the conversation into the centre of the app and hides the panel.
  void widenNow() {
    final held = _session;
    if (held == null) return;
    hide();
    widen(held);
  }

  /// Shows the assistant's conversation in the centre of the app, opening its session first when this app has not. The chat-only app,
  /// which has no panel, starts it from its list this way. A refusal is thrown in the host's words.
  Future<void> openInCentre() async {
    if (!configured) return;
    final held = _session;
    if (held == null || !isOpen(held)) await _open();
    final opened = _session;
    if (opened == null) throw StateError(_problem ?? 'the assistant did not open');
    widen(opened);
  }

  Future<void> _open() async {
    if (_opening) return;
    _opening = true;
    _problem = null;
    _session = null;
    notifyListeners();
    try {
      final opened = AssistantOpened.parse(await _call('assistant/open', const {}));
      if (opened == null) throw StateError('the host did not name the assistant\'s session');
      final attached = await attach(opened);
      if (!_disposed) _session = attached;
    } on Object catch (error) {
      if (!_disposed) _problem = hostWords(error);
    } finally {
      _opening = false;
      if (!_disposed) notifyListeners();
    }
  }

  @override
  void dispose() {
    _disposed = true;
    super.dispose();
  }
}
