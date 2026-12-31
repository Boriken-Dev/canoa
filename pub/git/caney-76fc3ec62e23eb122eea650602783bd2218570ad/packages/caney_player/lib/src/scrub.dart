import 'values.dart';

/// A word of what an engine says. An address may hold any mark but these.
final _word = RegExp(r'[^\s"<>]+');

/// What makes a word an address or a part of one: a path, a query or a scheme.
final _address = RegExp(
  r'[/?]|\b(?:https?|wss?|blob|data|file|rtsp):',
  caseSensitive: false,
);

/// Decodes a percent-encoded part, or returns null where the encoding is not UTF-8 or is incomplete.
String? _decode(String value, {bool query = false}) {
  try {
    return query ? Uri.decodeQueryComponent(value) : Uri.decodeComponent(value);
  } on Object {
    return null;
  }
}

/// An engine's words about [way] with every address and header taken out, also an address written in part.
String scrub(String words, PlayerWay way) {
  try {
    return _scrub(words, way);
  } on Object {
    // An address that cannot be inspected may still carry secrets.
    return '';
  }
}

String _scrub(String words, PlayerWay way) {
  var said = words.replaceAllMapped(
    _word,
    (word) => _address.hasMatch(word[0]!) ? '…' : word[0]!,
  );
  final secrets = <String>[
    for (final address in [
      way.address,
      for (final file in way.subtitles) file.address,
    ]) ...[
      address.host,
      // The name and password an address carries, together and each.
      address.userInfo,
      ?_decode(address.userInfo),
      for (final part in address.userInfo.split(':')) ...[
        if (part.length > 3) part,
        if (_decode(part) case final decoded? when decoded.length > 3) decoded,
      ],
      if (address.path.length > 1) address.path,
      if (address.query.length > 1) address.query,
      // A list's own name, and the ticket an address carries as a part of its path.
      for (final part in address.path.split('/')) ...[
        if (part.length > 5) part,
        if (_decode(part) case final decoded? when decoded.length > 5) decoded,
      ],
      for (final pair in address.query.split('&'))
        if (pair.indexOf('=') case final eq when eq >= 0) ...[
          if (pair.substring(eq + 1) case final raw when raw.length > 3) raw,
          if (_decode(pair.substring(eq + 1), query: true) case final decoded?
              when decoded.length > 3)
            decoded,
        ],
    ],
    for (final value in way.headers.values) ...[
      value,
      ...value.split(' ').where((part) => part.length > 5),
    ],
    ...way.headers.keys.where((name) => name.length > 3),
  ]..sort((a, b) => b.length.compareTo(a.length));
  for (final secret in secrets) {
    if (secret.isNotEmpty) {
      said = said.replaceAll(
        RegExp(RegExp.escape(secret), caseSensitive: false),
        '…',
      );
    }
  }
  return said;
}
