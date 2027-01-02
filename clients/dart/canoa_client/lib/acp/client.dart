import 'dart:async';
import 'dart:convert';

import 'package:coqui_acp/coqui_acp.dart';
import 'package:coqui_acp/page.dart';
import 'package:coqui_transport_web/coqui_transport_web.dart';

import '../accounts/account_meta.dart' show accountMeta, maxMessageMeta;
import '../brand.dart';
import '../chat/agent_events.dart';
import '../chat/timing_log.dart';
import 'delegate.dart';
import 'delegate_targets.dart';
import 'hub_wire.dart';
import 'link_secret.dart';
import 'message_limit.dart';
import 'mcp_list.dart';
import 'noise_secret.dart';
import 'secret_wire.dart';
import 'usage_wire.dart';

export 'package:coqui_acp/coqui_acp.dart';
export 'delegate.dart' show DelegateNotice;
export 'mcp_list.dart' show McpInventory, McpResource, McpServerStatus, McpTool;
export 'answers.dart';
export 'hub_wire.dart' show HubAnswered, HubApproved, HubClient, HubClosed, HubEnded, HubEvent, HubPresence, HubWire;
export 'link_secret.dart' show LinkSecretIdentity, linkSecretIdentity;
export 'secret_wire.dart' show AgentSecrets;

/// A proven peer, and the channel that keeps everything after the proof with that peer.
final class VerifiedPeer {
  const VerifiedPeer(this.peerId, this.channel, {this.noise});
  final String peerId;
  final WebChannel channel;

  /// Set when this app's own Noise key made the proof: what that gave secret prompts, which may be no identity at all. Null for a
  /// proof by any other method, so the method is never read from anything a caller can write.
  final NoiseSecrets? noise;
}

/// Must cryptographically verify the remote peer, not trust a supplied ID, and answer with a channel whose messages
/// are tied to that proof: a plain channel after a proof belongs to whoever carries it.
typedef VerifyAcpPeer = Future<VerifiedPeer> Function(WebChannel channel, String expectedPeerId);

/// What an agent's `initialize` answer says about the agent itself, read from the answer as it passes, since the shared client
/// keeps only the version and capabilities. All of it is the agent's to say.
final class AgentIdentity {
  /// `agentInfo` in v1, `info` in v2; null when the agent sent none.
  String? name, title, version;

  /// The keys of `initialize`'s `_meta` that are `true`: an agent that sends no `agentInfo` (Grok's sends `grokShell` and
  /// `agentVersion`) is known by them.
  List<String> markers = const [];

  /// The account the host ran this connection on, and the pool it took it from when the client named a pool, as the answer's
  /// `_meta` says them; null when the host named none.
  String? ranOnAccount, ranOnPool;

  /// The longest message the host takes, `[host] max_message_bytes`, as the answer's `_meta` says it; null when the host named none.
  int? maxMessageBytes;

  /// The usage extension, when the agent advertised it.
  UsageSupport? usage;

  /// The method that opens an earlier session again, as the client picks it: `session/resume` where both are offered, or null
  /// when the agent offers none.
  String? reopenBy;

  bool _seen = false;

  /// Whether the answer to `initialize` has passed.
  bool get seen => _seen;

  /// Bounded, since an agent can send any amount.
  static String? _text(Object? value) =>
      value is String && value.trim().isNotEmpty ? (value.length > 200 ? value.substring(0, 200) : value.trim()) : null;

  /// Reads the `initialize` answer as it passes, leaving every message untouched.
  String inspect(String message) {
    // Only the first answer naming a protocol version is read; every other message passes untouched.
    if (_seen || !message.contains('protocolVersion')) return message;
    final Object? decoded;
    try {
      decoded = jsonDecode(message);
    } on FormatException {
      return message;
    }
    if (decoded is! Map || decoded['result'] is! Map) return message;
    final result = decoded['result'] as Map;
    final version = result['protocolVersion'];
    if (version != 1 && version != 2) return message;
    _seen = true;
    final info = result[version == 2 ? 'info' : 'agentInfo'];
    if (info is Map) {
      name = _text(info['name']);
      title = _text(info['title']);
      this.version = _text(info['version']);
    }
    final meta = result['_meta'];
    if (meta is Map) {
      markers = [for (final MapEntry(:key, :value) in meta.entries) if (value == true && key is String) key];
      this.version ??= _text(meta['agentVersion']);
      if (meta[maxMessageMeta] case final int bytes when bytes > 0) maxMessageBytes = bytes;
      if (meta[accountMeta] case final Map<Object?, Object?> account) {
        ranOnAccount = _text(account['name']);
        ranOnPool = _text(account['pool']);
      }
    }
    final capabilities = result[version == 2 ? 'capabilities' : 'agentCapabilities'];
    bool says(List<String> path) {
      Object? at = capabilities;
      for (final step in path) {
        if (at is! Map) return false;
        at = at[step];
      }
      return at == true || at is Map;
    }
    usage = UsageSupport.parse(capabilities is Map ? capabilities['_meta'] : null);
    reopenBy = version == 2 || says(const ['sessionCapabilities', 'resume'])
        ? 'session/resume'
        : says(const ['loadSession'])
        ? 'session/load'
        : null;
    return message;
  }
}

/// Answers a permission request [from] the client it reached, which names the conversation it belongs to along with its session
/// id: an agent chooses its own session ids, and two agents can choose the same one.
typedef AgentDecider = Future<AcpDecision> Function(AcpPermissionRequest request, VerifiedAgent from);

/// Puts an agent's question [from] the client it reached to the person, as [AgentDecider] does a permission request.
typedef AgentElicitor = Future<AcpElicitationAnswer> Function(AcpElicitation request, VerifiedAgent from);

/// An ACP client that cannot exist until its peer is proven: Canoa's own rule, on the shared client.
final class VerifiedAgent {
  VerifiedAgent._(AcpClient Function(AcpDecider? decider, AcpElicitor? elicitor) client, this.peerId, this.identity, this._usage,
      AgentDecider? decider, {AgentElicitor? elicitor, this.isChild = false, this._delegate, this._mcp, this.linkSecrets, this.noiseSecrets, this.provedByNoise = false, HubWire? hub})
      : hub = hub ?? HubWire() {
    _client = client(
      decider == null ? null : (request) => decider(request, this),
      elicitor == null ? null : (request) => elicitor(request, this),
    );
  }

  late final AcpClient _client;
  final String peerId;

  /// Whether this is a program this app started, named in [peerId] as `local:<label>`.
  final bool isChild;

  /// What binds this app's secret answers on the in-process link, and the host's identity on it: set only for a link to the host in
  /// this process, which the host binds by a secret it minted. Null for any other connection.
  final LinkSecretIdentity? linkSecrets;

  /// What binds this app's secret answers on a connection its own Noise key proved, and the host's identity on it (the peer id it proved):
  /// set only for such a connection, by the Diffie-Hellman of the two static keys. Null for any other connection.
  final SecretIdentity? noiseSecrets;

  /// Whether this app's own Noise key proved the connection. Such a connection binds by [noiseSecrets] or not at all, never by the store's identity.
  final bool provedByNoise;

  /// What the agent said about itself when it was initialized.
  final AgentIdentity identity;

  final UsageWire _usage;
  final DelegateWire? _delegate;
  final McpListWire? _mcp;

  /// What the host's session hub said on this connection: who else is attached, a request another client answered, and the cursor
  /// of the last message seen. Empty for an agent the host does not keep for several clients.
  final HubWire hub;

  /// The host's events about the tasks a session handed on, as their params; empty when this connection takes none.
  Stream<DelegateNotice> get taskEvents => _delegate?.events ?? Stream<DelegateNotice>.empty();

  /// Whether this connection told the host it can show tasks, answer for them and stop them.
  bool get takesTasks => _delegate?.optIn ?? false;

  /// Asks the host to stop [sessionId]'s tasks, or only [taskId]. Whether the host said it did.
  Future<bool> stopTasks(String sessionId, {String? taskId}) async => await _delegate?.stop(sessionId, taskId: taskId) ?? false;

  /// What [sessionId] may hand a task to; null when the host did not say. [source] asks for that agent's models as well.
  Future<DelegateTargets?> delegateTargets(String sessionId, {String? source}) async => await _delegate?.targets(sessionId, source: source);

  /// What handing [kind] on would give a task; null when the host did not say.
  Future<ContextPreview?> delegateContext(String sessionId, String kind) async => await _delegate?.contextPreview(sessionId, kind);

  /// Narrows what [sessionId] may delegate to; whether the host took it.
  Future<bool> delegateSetup(String sessionId, {List<String>? sources, String? defaultSource, int? maxRunning, List<String>? context}) async =>
      await _delegate?.setup(sessionId, sources: sources, defaultSource: defaultSource, maxRunning: maxRunning, context: context) ?? false;

  /// Asks the host to start the person's own task in [sessionId].
  Future<DelegateOutcome> delegateStart(String sessionId, DelegateRequest request) async =>
      await _delegate?.start(sessionId, request) ?? const DelegateRefused('This connection takes no tasks.');

  /// Lists the MCP tools and resources of every server attached to [sessionId]; null when the host did not answer or refused it.
  Future<McpInventory?> mcpList(String sessionId) async => _mcp?.list(sessionId);

  /// The updates the host kept of [taskId]; null when it has none to give.
  Future<List<Map<String, Object?>>?> taskHistory(String sessionId, String taskId) async => _delegate?.history(sessionId, taskId);

  /// Whether the agent advertised the usage extension.
  bool get reportsUsage => identity.usage != null;

  /// The reports the agent sends when one changes.
  Stream<UsageNotice> get usageNotices => _usage.notices;

  /// Asks the agent for its report, with [sessionId]'s spend; null when it has none to give.
  Future<UsageReport?> fetchUsage({String? sessionId}) => reportsUsage ? _usage.fetch(sessionId: sessionId) : Future<UsageReport?>.value();

  static Future<VerifiedAgent> open(
    WebChannel channel, {
    required String expectedPeerId,
    required VerifyAcpPeer verifyPeer,
    Duration verificationTimeout = const Duration(seconds: 10),
    AgentDecider? decider,
    AgentElicitor? elicitor,
    Map<String, Object?> initializeMeta = const {},
    ProfileApprover? approver,
    AgentSecrets? secrets,
    HostLimit? limit,
  }) async {
    if (expectedPeerId.isEmpty) throw ArgumentError.value(expectedPeerId, 'expectedPeerId');
    try {
      final actual = await verifyPeer(channel, expectedPeerId).timeout(verificationTimeout);
      if (actual.peerId != expectedPeerId) {
        await actual.channel.close();
        throw const AcpFailure('Verified peer does not match expected identity');
      }
      final proven = actual.channel;
      final identity = AgentIdentity();
      final usage = UsageWire(proven.send, initializeMeta: initializeMeta, approver: approver);
      // A person who can answer permission requests can answer a task's, which come the same way.
      final delegate = DelegateWire(proven.send, optIn: decider != null);
      final mcp = McpListWire(proven.send);
      final hub = HubWire();
      // Only a host whose peer id was proven can ask for a secret: the answer is bound to that identity, and a program this app
      // started, or a provider, has none. A connection this app's own Noise key proved binds by the two static keys alone and offers
      // nothing else; one whose proof gave no usable key of the host's offers nothing at all.
      final noise = actual.noise;
      final noiseIdentity = noise?.identity;
      final secretWire = secrets == null || (noise != null && noiseIdentity == null)
          ? null
          : SecretWire(proven.send, secrets, offer: noiseIdentity?.offer);
      final client = VerifiedAgent._(
        (decider, elicitor) => AcpClient(
          incoming: proven.messages
              .where((message) => !usage.answersApproval(message) && !(secretWire?.answers(message) ?? false) && !delegate.takes(message) && !mcp.takes(message))
              .map(identity.inspect)
              .map(hub.incoming)
              .map(usage.incoming),
          send: (message) {
            final sent = _withOffer(secretWire, delegate.outgoing(usage.outgoing(hub.outgoing(message))));
            final why = limit?.refuses(sent);
            return why == null ? proven.send(sent) : Future.error(AcpFailure(why));
          },
          closeSource: proven.close,
          decider: decider,
          elicitor: elicitor,
          clientName: Brand.program,
          clientVersion: '0.0.1',
        ),
        actual.peerId,
        identity,
        usage,
        decider,
        elicitor: elicitor,
        delegate: delegate,
        mcp: mcp,
        noiseSecrets: secretWire == null ? null : noiseIdentity,
        provedByNoise: noise != null,
        hub: hub,
      );
      secretWire?.agent = client;
      return client;
    } catch (_) {
      await channel.close();
      rethrow;
    }
  }

  static String _withOffer(SecretWire? wire, String message) => wire == null ? message : wire.outgoing(message);

  /// A child of this app, speaking ACP on its standard streams. It is the person's own program, so nothing needs proving.
  factory VerifiedAgent.fromChild({
    required String label,
    required Stream<String> messages,
    required Future<void> Function(String) send,
    required Future<void> Function() close,
    AgentDecider? decider,
    AgentElicitor? elicitor,
    Map<String, Object?> initializeMeta = const {},
    ProfileApprover? approver,
    AgentSecrets? secrets,
    LinkSecretIdentity? linkSecrets,
  }) {
    final identity = AgentIdentity();
    final usage = UsageWire(send, initializeMeta: initializeMeta, approver: approver);
    final delegate = DelegateWire(send, optIn: decider != null);
    final mcp = McpListWire(send);
    final hub = HubWire();
    // Only the link to the host in this process, which has the secret it shares with it, can be asked for one.
    final secretWire = secrets == null || linkSecrets == null ? null : SecretWire(send, secrets, offer: linkSecrets.identity.offer);
    final client = VerifiedAgent._(
      (decider, elicitor) => AcpClient(
        incoming: messages
            .where((message) => !usage.answersApproval(message) && !(secretWire?.answers(message) ?? false) && !delegate.takes(message) && !mcp.takes(message))
            .map(identity.inspect)
            .map(hub.incoming)
            .map(usage.incoming),
        send: (message) => send(_withOffer(secretWire, delegate.outgoing(usage.outgoing(hub.outgoing(message))))),
        closeSource: close,
        decider: decider,
        elicitor: elicitor,
        clientName: Brand.program,
        clientVersion: '0.0.1',
        // A command that downloads itself the first time (an `npx` adapter, say) answers nothing until it has.
        requestTimeout: const Duration(minutes: 3),
      ),
      'local:$label',
      identity,
      usage,
      decider,
      elicitor: elicitor,
      isChild: true,
      delegate: delegate,
      mcp: mcp,
      linkSecrets: secretWire == null ? null : linkSecrets,
      hub: hub,
    );
    secretWire?.agent = client;
    return client;
  }

  /// Over a connection a browser's provider holds. The proof is the provider's, and without one there is no client.
  static Future<VerifiedAgent> fromProvider(
    AcpPageConnection connection, {
    AgentDecider? decider,
    AgentElicitor? elicitor,
    Map<String, Object?> initializeMeta = const {},
  }) async {
    final agent = connection.agent;
    final peer = agent.peer;
    if (!agent.verified || peer == null) {
      await connection.close();
      throw const AcpFailure('The browser has not proven who this agent is');
    }
    final identity = AgentIdentity();
    final usage = UsageWire(connection.send, initializeMeta: initializeMeta);
    final hub = HubWire();
    return VerifiedAgent._(
      (decider, elicitor) => AcpClient(
        incoming: connection.messages.map(identity.inspect).map(hub.incoming).map(usage.incoming),
        send: (message) => connection.send(usage.outgoing(hub.outgoing(message))),
        closeSource: connection.close,
        decider: decider,
        elicitor: elicitor,
        clientName: Brand.program,
        clientVersion: '0.0.1',
      ),
      peer,
      identity,
      usage,
      decider,
      elicitor: elicitor,
      hub: hub,
    );
  }

  Stream<AcpSessionUpdate> get updates => _client.updates;
  Stream<AcpEvent> get events => _client.events;
  bool get isClosed => _client.isClosed;
  int? get protocolVersion => _client.protocolVersion;
  Future<void> initialize() => timed('initialize', _client.initialize);
  Future<AcpDescription> describe() => _client.describe();
  Future<String> createSession({required String cwd, AcpSessionSetup setup = AcpSessionSetup.none}) =>
      timed('session_new', () => _client.createSession(cwd: cwd, setup: setup));
  Future<AcpOpenedSession> openSession({required String cwd, AcpSessionSetup setup = AcpSessionSetup.none}) =>
      timed('session_new', () => _client.openSession(cwd: cwd, setup: setup));
  bool takesMcp(AcpMcpTransport transport) => _client.takesMcp(transport);
  bool get takesSystemPrompt => _client.takesSystemPrompt;
  bool get takesAdditionalDirectories => _client.takesAdditionalDirectories;
  Future<Map<String, dynamic>> setConfigOption(String sessionId, String configId, String value) =>
      timed('set_config_option', () => _client.setConfigOption(sessionId, configId, value));
  Future<void> setMode(String sessionId, String modeId) => timed('set_mode', () => _client.setMode(sessionId, modeId));
  Future<AcpOpenedSession> resumeSession(String id, {required String cwd, bool replayHistory = false}) =>
      _client.resumeSession(id, cwd: cwd, replayHistory: replayHistory);
  bool get takesImages => _client.takesImages;
  bool get takesFiles => _client.takesFiles;
  bool get canReopenSessions => _client.canReopenSessions;
  Future<AcpSessionPage> listSessions({String? cwd, String? cursor}) => _client.listSessions(cwd: cwd, cursor: cursor);
  /// Attaches to [id], a session the host keeps running for several clients, with its conversation replayed: all of it, or only
  /// what follows [cursor], a value [HubWire.cursorOf] gave an earlier connection. Listen to [updates] first.
  Future<AcpOpenedSession> attachSession(String id, {required String cwd, String? cursor}) {
    hub.arm(id, cursor: cursor);
    return _client.resumeSession(id, cwd: cwd, replayHistory: true);
  }

  Future<AcpOpenedSession> reopenSession(String id, {required String cwd, AcpSessionSetup setup = AcpSessionSetup.none}) =>
      _client.reopenSession(id, cwd: cwd, setup: setup);
  Future<String?> prompt(String sessionId, String text, {List<AcpAttachment> attachments = const []}) {
    if (!timingOn) return _client.prompt(sessionId, text, attachments: attachments);
    final watch = Stopwatch()..start();
    var anyUpdate = false;
    StreamSubscription<AcpSessionUpdate>? seen;
    seen = _client.updates.listen((update) {
      if (!anyUpdate) {
        anyUpdate = true;
        timingMark('first_update', watch.elapsedMilliseconds);
      }
      if (update.kind == 'agent_message_chunk') {
        timingMark('first_token', watch.elapsedMilliseconds);
        seen?.cancel();
      }
    });
    // Under ACP v2 the call answers when the agent acknowledges the message, not when the turn ends.
    return timed('prompt_ack', () => _client.prompt(sessionId, text, attachments: attachments));
  }
  Future<void> cancel(String sessionId) => _client.cancel(sessionId);
  Stream<AcpSteered> get steered => _client.steered;
  bool canSteer(String sessionId) => _client.canSteer(sessionId);
  Future<void> steer(String sessionId, String id, String text, {List<AcpAttachment> attachments = const []}) =>
      _client.steer(sessionId, id, text, attachments: attachments);
  Future<void> closeSession(String sessionId) => _client.closeSession(sessionId);
  final _afterClose = <Future<void> Function()>[];

  /// Runs [action] once this client is closed, as for files written for its sessions.
  void afterClose(Future<void> Function() action) => _afterClose.add(action);

  Future<void> close() async {
    try {
      await _client.close();
    } finally {
      _usage.close();
      _delegate?.close();
      _mcp?.close();
      hub.close();
      final actions = [..._afterClose];
      _afterClose.clear();
      for (final action in actions) {
        await action();
      }
    }
  }
}
