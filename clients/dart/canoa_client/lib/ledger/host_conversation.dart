/// A session on the host this client is using. Each client resolves the entry
/// and session through its own connection to that host.
final class HostConversation {
  const HostConversation(this.entry, this.session);

  static const parameter = 'conversation';
  static const flag = '--conversation';
  static const _prefix = 'session:';

  final String entry;
  final String session;

  String get key =>
      '$_prefix${Uri.encodeComponent(entry)}/${Uri.encodeComponent(session)}';

  static HostConversation? parse(String key) {
    if (!key.startsWith(_prefix)) return null;
    final parts = key.substring(_prefix.length).split('/');
    if (parts.length != 2 || parts.any((part) => part.isEmpty)) return null;
    try {
      return HostConversation(
        Uri.decodeComponent(parts.first),
        Uri.decodeComponent(parts.last),
      );
    } on ArgumentError {
      return null;
    } on FormatException {
      return null;
    }
  }

  Uri? at(Object? address) {
    final base = address is String ? Uri.tryParse(address) : null;
    if (base == null ||
        !(base.isScheme('http') || base.isScheme('https')) ||
        base.host.isEmpty) {
      return null;
    }
    return Uri(
      scheme: base.scheme,
      host: base.host,
      port: base.port,
      path: base.path.isEmpty ? '/' : base.path,
      queryParameters: {parameter: key},
    );
  }
}
