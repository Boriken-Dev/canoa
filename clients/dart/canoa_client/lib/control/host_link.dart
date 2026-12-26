import 'dart:typed_data';

import '../acp/link_secret.dart' show LinkSecretIdentity;

/// A connection to one of a running host's entries from inside this process: whole ACP messages each way, with no proof, since
/// nothing outside the process can hold one. Closing it ends the entry's agent for it.
abstract interface class HostLink {
  /// What the entry's agent sends; ends once the link has.
  Stream<String> get messages;

  /// Sends one message, waiting while the host has taken too many. Throws [StateError] once the link has ended.
  Future<void> send(String message);
  Future<void> close();
}

/// A link that holds the secret its host shares with this process for the secret prompts of the links it opens: minted by the host,
/// kept in memory, and never sent anywhere. Only a link to a host in this process has one.
abstract interface class HostLinkSecret {
  /// The 32 bytes, once: the link forgets them as it hands them over, and the caller zeroes them after deriving what it needs. Null
  /// when the host had none to give, or they were taken already.
  Uint8List? takeLinkSecret();
}

/// A link to a host over the network whose peer proof left a key to bind secret answers with: this app's own key and the host's
/// identity, as the proof showed it. A link to a host in this process has [HostLinkSecret] instead.
abstract interface class HostLinkBinding {
  /// Null where the proof gave no key to bind by, so the host is offered nothing and asks no typed secret.
  Future<LinkSecretIdentity?> secretBinding();
}
