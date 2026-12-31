import 'dart:async';
import 'dart:convert';

import '../acp/link_secret.dart';
import '../l10n/base_text.dart';
import 'host_link.dart';

/// The host's refusal to keep a saved secret, as data: the secret's member and the setting that caused it.
final class FieldRefusal {
  const FieldRefusal(this.member, this.setting);

  final String member, setting;

  /// The refusal of a secret to be entered again in the `data` of an error, when that is what it says.
  static FieldRefusal? enterAgain(Object? data) {
    if (data is! Map || data['keyword'] != 'enterAgain') return null;
    final member = data['member'], setting = data['setting'];
    return member is String && setting is String ? FieldRefusal(member, setting) : null;
  }
}

/// The host answered a control request with an error.
final class ControlFailed implements Exception {
  const ControlFailed(this.code, this.message, {this.field});

  /// JSON-RPC's code: `-32001` is a grant the caller lacks, `-32002` a limit or a refusal, `-32003` nothing by that name,
  /// `-32602` bad parameters.
  final int code;
  final String message;

  /// The field to enter again, when the refusal is of one.
  final FieldRefusal? field;

  @override
  String toString() => 'the host refused: $message ($code)';
}

/// The host's words for why a request failed: the refusal as the host wrote it, or [error] without its Dart wrapper prefix.
String hostWords(Object error) => switch (error) {
  ControlFailed(:final message) => message,
  StateError(:final message) => message,
  _ => '$error'.replaceFirst(RegExp(r'^(Bad state|Exception): '), ''),
};

/// Whether [error] is the control link ending under a request, which says nothing of what the host was asked: it may well have
/// done it, and a restart is the usual reason.
bool linkEnded(Object error) => error is LinkEnded;

/// A request that failed because the link to the host ended, or could not be made again after it had: the host was not refusing.
final class LinkEnded extends StateError {
  LinkEnded() : super('the link to the host has ended');

  /// The sentence a page shows for it; a program with a person's language sets its own.
  static String Function() words = () => baseStrings[baseLanguage]!['host.link_lost']!;

  @override
  String get message => words();

  @override
  String toString() => message;
}

/// What a long request hears while it runs: the host's notifications naming it, and the questions the host puts to the caller.
final class ControlListener {
  const ControlListener({this.onNotification, this.onRequest});

  /// A notification of the host about this request (`store/progress`), with its params.
  final void Function(String method, Map<String, Object?> params)? onNotification;

  /// A request of the host to the caller (`store/ask`): the result to answer with. A throw answers with an error.
  final Future<Object?> Function(String method, Map<String, Object?> params)? onRequest;
}

/// What the host pushed on its own, naming no request: a shell's output or its end.
final class ControlPush {
  const ControlPush(this.method, this.params);

  final String method;
  final Map<String, Object?> params;
}

/// The host's control channel (`@control`) over a link: requests with the answers matched to them by number.
final class ControlClient {
  ControlClient(this._link, {this.timeout = const Duration(seconds: 30), this.language}) {
    _listening = _link.messages.listen(_heard, onDone: _ended, onError: (Object _) => _ended());
  }

  final HostLink _link;

  /// How long an answer may take before the request is given up.
  final Duration timeout;

  /// The language the person reads, as `es` or `es-PR`: the host answers the methods of [describedMethods] and the namespaces of [describedNamespaces] in it. Null asks for English.
  final String Function()? language;

  /// The methods whose answer carries descriptions a person reads (a provider's form, a Store type's page, an account kind's sign-in),
  /// which the host says in the language the call names. The same list as the host's.
  static const describedMethods = {
    'providers/list',
    'profile_items/list',
    'content/schemes',
    'store/catalogs',
    'store/list',
    'store/overview',
    'store/extensions',
    'store/models',
    'telemetry/catalog',
    'history/stores',
    'accounts/providers',
    'accounts/catalog',
    'routes/list',
    'routes/offers',
    'environments/offers',
    'speech/offers',
    'speech/providers',
    'notify/notifiers',
    'notify/events',
    'speech/voices',
    'kb/offers',
  };

  /// The namespaces of the layers and services the host carries (the secrets, the mail): every method of one answers in the language
  /// the call names, and a library behind it may read `language` too.
  static const describedNamespaces = {'secrets', 'mail'};

  /// Whether the host says the answer to [method] in the language a call names.
  static bool describes(String method) => describedMethods.contains(method) || describedNamespaces.contains(method.split('/').first);

  /// The member of a call that names [language]: `language` except for `speech/voices`, whose own `language` picks the voices that
  /// speak it.
  static String languageMember(String method) => method == 'speech/voices' ? 'words_language' : 'language';
  late final StreamSubscription<String> _listening;
  final _waiting = <int, Completer<Object?>>{};
  final _listeners = <int, ControlListener>{};
  int _next = 0;
  bool _over = false;
  final _done = Completer<void>();

  /// The result of [method], or a [ControlFailed] with the host's error. [listener] hears what the host says meanwhile, and
  /// [wait] replaces [timeout] for a request that takes long.
  Future<Object?> call(
    String method, [
    Map<String, Object?> params = const {},
    ControlListener? listener,
    Duration? wait,
  ]) async {
    if (_over) throw LinkEnded();
    final member = languageMember(method);
    final said = describes(method) && !params.containsKey(member) ? language?.call() : null;
    if (said != null && said.isNotEmpty) params = {...params, member: said};
    final id = ++_next;
    final answer = Completer<Object?>();
    _waiting[id] = answer;
    if (listener != null) _listeners[id] = listener;
    // Listened to before the send: a link that ends during it fails the answer, and an answer nobody listens to yet is an uncaught error.
    final answered = answer.future.timeout(wait ?? timeout)..ignore();
    try {
      await _link.send(jsonEncode({'jsonrpc': '2.0', 'id': id, 'method': method, 'params': params}));
      return await answered;
    } finally {
      _waiting.remove(id);
      _listeners.remove(id);
    }
  }

  final _pushes = StreamController<ControlPush>.broadcast(sync: true);

  /// What the host pushes under `terminal/`, `notify/` and `roles/`: a shell's output, a notice, or a move a role made; `asks/changed`,
  /// when an ask an agent left moved; `setup/changed`, when
  /// what the host needs set up moved; `extensions/changed`, when the libraries it serves changed; the
  /// `store/job` of a link that watches the Store's jobs; and the `accounts/sign_in` of a link that watches the sign-ins.
  /// It names no request (a terminal's `id` is a shell's), so it is not routed
  /// to a request's listener. A broadcast stream: whoever listens hears what comes after.
  Stream<ControlPush> get pushes => _pushes.stream;

  /// Whether the link has ended, so nothing more can be asked.
  bool get over => _over;

  /// Completes when the link ends, whoever ended it.
  Future<void> get ended => _done.future;

  Future<LinkSecretIdentity?>? _secrets;

  /// What binds this app's sealed answers to the host's questions on this link, derived from the secret the host shares with this
  /// process (which the link hands over once and the bytes are then zeroed). Null where the link has none, so the host asks nothing.
  Future<LinkSecretIdentity?> linkSecrets() => _secrets ??= _readLinkSecrets();

  Future<LinkSecretIdentity?> _readLinkSecrets() async {
    final link = _link;
    if (link is HostLinkBinding) return (link as HostLinkBinding).secretBinding();
    final secret = link is HostLinkSecret ? (link as HostLinkSecret).takeLinkSecret() : null;
    if (secret == null) return null;
    try {
      return await linkSecretIdentity(secret);
    } on Object {
      return null;
    } finally {
      secret.fillRange(0, secret.length, 0);
    }
  }

  void _heard(String line) {
    final Object? message;
    try {
      message = jsonDecode(line);
    } on FormatException {
      return;
    }
    if (message is! Map) return;
    final method = message['method'];
    if (method is String) {
      _called(method, message);
      return;
    }
    if (message['id'] is! int) return;
    final waiting = _waiting[message['id']];
    if (waiting == null || waiting.isCompleted) return;
    if (message['error'] case final Map<Object?, Object?> error) {
      waiting.completeError(ControlFailed(error['code'] is int ? error['code'] as int : 0, '${error['message']}', field: FieldRefusal.enterAgain(error['data'])));
    } else {
      waiting.complete(message['result']);
    }
  }

  /// The host speaking first: a notification names the request it belongs to in its params; a question has an id of its own
  /// and goes to the oldest request that listens for questions.
  void _called(String method, Map<Object?, Object?> message) {
    final params = <String, Object?>{
      if (message['params'] case final Map<Object?, Object?> given)
        for (final MapEntry(:key, :value) in given.entries) '$key': value,
    };
    final id = message['id'];
    if (id == null) {
      if (method.startsWith('terminal/') ||
          method.startsWith('notify/') ||
          method.startsWith('roles/') ||
          method == 'setup/changed' ||
          method == 'extensions/changed' ||
          method == 'asks/changed' ||
          (method == 'store/job' && params['id'] is! int) ||
          method == 'accounts/sign_in') {
        if (!_pushes.isClosed) _pushes.add(ControlPush(method, params));
        return;
      }
      final owner = params['id'];
      if (owner is int) _listeners[owner]?.onNotification?.call(method, params);
      return;
    }
    final asked = _listeners.values.where((each) => each.onRequest != null).firstOrNull?.onRequest;
    if (asked == null) {
      _send({'jsonrpc': '2.0', 'id': id, 'error': {'code': -32601, 'message': 'the caller answers no $method'}});
      return;
    }
    unawaited(() async {
      try {
        _send({'jsonrpc': '2.0', 'id': id, 'result': await asked(method, params)});
      } on Object catch (error) {
        _send({'jsonrpc': '2.0', 'id': id, 'error': {'code': -32603, 'message': '$error'}});
      }
    }());
  }

  void _send(Map<String, Object?> message) {
    if (_over) return;
    unawaited(_link.send(jsonEncode(message)).catchError((Object _) {}));
  }

  void _ended() {
    _over = true;
    if (!_done.isCompleted) _done.complete();
    unawaited(_pushes.close());
    for (final waiting in _waiting.values) {
      if (!waiting.isCompleted) waiting.completeError(LinkEnded());
    }
  }

  Future<void> close() async {
    _over = true;
    // A stream may finish its cancel only once its link has closed.
    final cancelling = _listening.cancel();
    _ended();
    await _link.close();
    await cancelling;
  }
}
