import 'dart:async';
import 'dart:convert';

import 'package:coqui_acp/secret.dart';

import 'client.dart' show VerifiedAgent;

/// This app's identity for secret prompts: what binds its answers, what it knows of other identities, and what it offers a host.
typedef SecretIdentity = ({AcpSecretProver prover, AcpSecretVerifier verifier, AcpSecretsCapability offer});

/// What the host's secret prompts reach: a request for values, a show of values and the show's delivery, answered from the person's
/// own screen. The answers go back to the host on the connection that carried the question, never into the agent's conversation.
abstract interface class AgentSecrets {
  /// What this app offers the host, or null when it has no identity to bind answers with: the host is then told nothing, and serves
  /// its agents no secret tools.
  AcpSecretsCapability? get secretsCapability;

  /// The language the person reads, as `es` or `pt-BR`; empty when the app has none to name (the host then words its forms in English).
  String get secretsLanguage;

  Future<AcpSecretRequestReply> askSecret(AcpSecretRequestParams request, VerifiedAgent from);
  Future<AcpSecretShowOpened> openSecretShow(AcpSecretShowOpen open, VerifiedAgent from);

  /// True when the person saw the values and closed them.
  Future<bool> deliverSecretShow(AcpSecretShowDeliver deliver, VerifiedAgent from);

  /// The host gave up on the question [requestId] of [sessionId]: the card of it goes away. A question already answered or never
  /// asked is no error.
  void withdrawSecret(String sessionId, String requestId, VerifiedAgent from);
}

/// The host's notice that it gave up on a question nobody answered in time.
const String secretWithdrawMethod = '_coqui_acp/secret_withdraw';

/// The member of the offer in `initialize` that names the language the person reads, so the host words the forms it puts to them in it.
const String secretLanguageMeta = 'dev.boriken.canoa/language';

/// The secret-prompt extension on a connection to a host that was proven by its peer identity, beside the shared ACP client, which
/// never sees these messages: the capability added to `initialize`, and the host's three requests, answered on the same connection.
/// An answer holds only what the extension's types allow: the plain answers as text and each secret sealed to a key only the host
/// holds, so the agent, which the shared client serves, is handed none of it.
final class SecretWire {
  /// [_offer], when given, is what this connection offers the host in place of the one [_secrets] has: the link in this process offers
  /// its own binding only.
  SecretWire(this._send, this._secrets, {this._offer});

  final Future<void> Function(String) _send;
  final AgentSecrets _secrets;
  final AcpSecretsCapability? _offer;

  AcpSecretsCapability? get _capability => _offer ?? _secrets.secretsCapability;

  /// The client this wire serves, set when it is made; a question that comes before is refused.
  VerifiedAgent? agent;

  /// [message] on its way to the host, with the offer added when it is `initialize` and the app has an identity to offer it with.
  String outgoing(String message) {
    final offer = _capability;
    if (offer == null || !message.contains('"initialize"')) return message;
    final Object? decoded;
    try {
      decoded = jsonDecode(message);
    } on FormatException {
      return message;
    }
    if (decoded is! Map || decoded['method'] != 'initialize' || decoded['params'] is! Map) return message;
    final params = decoded['params'] as Map;
    final key = params['capabilities'] is Map ? 'capabilities' : 'clientCapabilities';
    final capabilities = params[key] is Map ? params[key] as Map : (params[key] = <String, Object?>{});
    final meta = capabilities['_meta'] is Map ? capabilities['_meta'] as Map : (capabilities['_meta'] = <String, Object?>{});
    meta[acpSecretsCapability] = offer.toJson();
    final language = _secrets.secretsLanguage;
    if (language.isNotEmpty) meta[secretLanguageMeta] = language;
    return jsonEncode(decoded);
  }

  static const _methods = {acpSecretRequestMethod, acpSecretShowOpenMethod, acpSecretShowDeliverMethod};

  /// Whether [message] is one of the host's secret requests, which this wire answers itself so the shared client never sees it.
  /// Without an offer made to the host, a request is refused all the same, and still not passed on.
  bool answers(String message) {
    // JSON may escape any character, so a message with a backslash is read whatever its text says.
    if (!message.contains('_coqui_acp/secret_') && !message.contains(r'\')) return false;
    final Object? decoded;
    try {
      decoded = jsonDecode(message);
    } on FormatException {
      return false;
    }
    if (decoded is Map && decoded['method'] == secretWithdrawMethod && decoded['id'] == null) {
      final params = decoded['params'];
      final from = agent;
      if (from != null && params is Map && params['sessionId'] is String && params['requestId'] is String) {
        _secrets.withdrawSecret(params['sessionId'] as String, params['requestId'] as String, from);
      }
      return true;
    }
    if (decoded is! Map || !_methods.contains(decoded['method']) || decoded['id'] == null) return false;
    final id = decoded['id'];
    final method = decoded['method'] as String;
    final params = decoded['params'];
    unawaited(() async {
      Map<String, Object?> body;
      try {
        body = {'result': await _run(method, params)};
      } on AcpSecretException {
        body = {'error': {'code': -32602, 'message': 'invalid params'}};
      } on Object {
        body = {'error': {'code': -32603, 'message': 'not answered'}};
      }
      try {
        await _send(jsonEncode({'jsonrpc': '2.0', 'id': id, ...body}));
      } on Object {
        // The link is gone; the host asks nothing more of it.
      }
    }());
    return true;
  }

  Future<Map<String, Object?>> _run(String method, Object? params) async {
    final offer = _capability;
    final from = agent;
    if (offer == null || from == null) throw const AcpSecretException(AcpSecretFailure.unsupported, 'no secrets offered');
    switch (method) {
      case acpSecretRequestMethod:
        if (!offer.request) throw const AcpSecretException(AcpSecretFailure.unsupported);
        final request = AcpSecretRequestParams.fromJson(params);
        return (await _secrets.askSecret(request, from)).toJson();
      case acpSecretShowOpenMethod:
        if (!offer.show) throw const AcpSecretException(AcpSecretFailure.unsupported);
        final open = AcpSecretShowOpen.fromJson(params);
        return (await _secrets.openSecretShow(open, from)).toJson();
      default:
        if (!offer.show) throw const AcpSecretException(AcpSecretFailure.unsupported);
        final deliver = AcpSecretShowDeliver.fromJson(params);
        return acpSecretShowDone(shown: await _secrets.deliverSecretShow(deliver, from));
    }
  }
}
