import 'dart:async';

import 'package:http/http.dart' as http;

import '../auth/peer_proof.dart';
import '../brand.dart';
import '../config/config_layers.dart' show decodeConfig;
import '../net/system_http.dart';
import '../served/app_base.dart';
import '../served/navigate.dart';
import '../served/web_mode.dart';

/// Whether this is a web page; Flutter's own `kIsWeb` would keep the peer test page, which `dart compile js` builds, from
/// compiling.
const _inPage = bool.fromEnvironment('dart.library.js_interop');

/// One entry the host that served this page lists.
final class ServedEntry {
  const ServedEntry({required this.name, required this.kind, required this.url, this.harness, this.title, this.missing = const []});

  final String name;

  /// `agent`, `provider`, `tool` or `control`.
  final String kind;

  /// Its WebSocket address.
  final String url;

  /// The provider id of a `harness` entry; null for any other.
  final String? harness;

  /// The entry's `title`; null shows its name.
  final String? title;

  /// The programs this entry's host did not find.
  final List<String> missing;
}

/// What the host that served this page says it serves, from the list beside the page, a document in the configuration file's
/// format (the file's own name, `Brand.configFile`). It only fills the
/// connect dialog: connecting still proves the host holds [peer]'s key, and the host still turns this browser away until
/// its key is accepted there.
final class ServedHost {
  const ServedHost({required this.peer, required this.method, required this.entries, this.control, this.os, this.user, this.web, this.admit});

  /// The account signed in to the `canoa portal` that served this page; null for any other server.
  final String? user;

  /// Where this page asks the host that serves it, which runs on the same computer as its client, to accept its key without a
  /// pairing step (the Office add-in on this computer); null for a host that offers nothing of the kind.
  final String? admit;

  /// The host's peer id.
  final String peer;

  /// The proof the host runs.
  final PeerMethod method;
  final List<ServedEntry> entries;

  /// The operating system the host runs on as Rust names it (`windows`, `linux`, `macos`), when it says; overlays are read for it.
  final String? os;

  /// Whether the person sits at the host's computer (`local`) or elsewhere (`remote`), when the host says.
  final WebMode? web;

  /// The host's control channel (its session list, folders, uploads and overlays), when it listens on an address a page may dial; a
  /// key reaches it only with the grants the host gives it. Not one of [entries]: it is no agent.
  final ServedEntry? control;

  static final _peerId = RegExp(r'^sha256:[0-9a-f]{64}$');

  /// The list `canoa serve` writes, read as the configuration file it is, or null for anything else: another server's page, or
  /// a list with an entry whose address is not a WebSocket's.
  static ServedHost? parse(String text) {
    try {
      final value = decodeConfig(text, name: Brand.configFile).data;
      final [peer, method, entries] = [value['peer'], value['method'], value['entries']];
      if (peer is! String || !_peerId.hasMatch(peer) || method is! String || entries is! List) return null;
      final served = <ServedEntry>[];
      ServedEntry? control;
      for (final entry in entries) {
        if (entry is! Map) return null;
        final [name, kind, url] = [entry['name'], entry['kind'], entry['url']];
        if (name is! String || kind is! String || url is! String) return null;
        final address = Uri.tryParse(url);
        if (address == null || !{'ws', 'wss'}.contains(address.scheme) || !address.hasAuthority) return null;
        final [harness, title] = [entry['harness'], entry['title']];
        final listed = ServedEntry(
          name: name,
          kind: kind,
          url: url,
          harness: harness is String ? harness : null,
          title: title is String ? title : null,
          missing: [if (entry['missing'] case final List missing) for (final program in missing) if (program is String) program],
        );
        if (kind == 'control') {
          control ??= listed;
        } else {
          served.add(listed);
        }
      }
      return ServedHost(
        peer: peer, method: PeerMethod.parse(method), entries: served, control: control,
        os: value['os'] is String ? value['os'] as String : null,
        web: WebMode.named(value['web']),
        user: value['user'] is String && (value['user'] as String).isNotEmpty ? value['user'] as String : null,
        admit: value['admit'] is String && (value['admit'] as String).startsWith('/') ? value['admit'] as String : null,
      );
    } on FormatException {
      return null;
    } on ArgumentError {
      return null;
    }
  }
}

/// How long a page waits for a host that is starting, and what it does meanwhile.
final class HostWait {
  const HostWait({this.every = const Duration(seconds: 2), this.upTo = const Duration(seconds: 90), this.starting, bool? inPage})
      : _page = inPage;

  /// The time between two asks.
  final Duration every;

  /// The time after which the wait ends in [HostNotStarted].
  final Duration upTo;

  /// Told each time the host is found not to be there yet.
  final void Function()? starting;

  final bool? _page;

  /// A fetch that failed is a host still starting only in a page, which a portal serves; elsewhere it is no host.
  bool get retriesFetch => _page ?? _inPage;
}

/// The host that serves this page did not come up within the wait.
final class HostNotStarted implements Exception {
  const HostNotStarted();

  @override
  String toString() => 'the host did not come up';
}

/// Reads the host's list (`Brand.configFile`) beside this page, as `canoa serve --web` serves it: null where the app is no web page or
/// the page came from anything else. A `401` is a portal saying nobody is signed in: [signedOut] is told the sign-in address
/// (in a page, by default, the browser goes there and this never answers, since the page is leaving), and the answer is null.
///
/// With [wait], a `503` (a portal starting the person's host) and, in a page, a fetch that failed are asked again every
/// [HostWait.every] until [HostWait.upTo] is over, which throws [HostNotStarted]. Without it they are null, as for any other answer.
Future<ServedHost?> loadServedHost({http.Client? client, Uri? base, void Function(Uri login)? signedOut, HostWait? wait}) async {
  if (!_inPage && base == null) return null;
  final ask = client ?? systemHttpClient();
  // A timer, not a clock read, so the wait ends by the time the zone runs on.
  var over = false;
  final deadline = wait == null ? null : Timer(wait.upTo, () => over = true);
  try {
    final page = base ?? appBase();
    // An extension's own page has no canoa serving it, so its address holds no list and a failed fetch is not a host starting.
    if (page.scheme != 'http' && page.scheme != 'https') return null;
    for (;;) {
      http.Response? response;
      try {
        response = await ask.get(page.resolve(Brand.configFile));
      } catch (_) {
        if (wait == null || !wait.retriesFetch) return null;
      }
      if (response != null) {
        if (response.statusCode == 401) {
          final login = page.resolve('portal/login');
          if (signedOut != null) {
            signedOut(login);
          } else if (_inPage) {
            navigateTo(login);
            await Completer<void>().future;
          }
          return null;
        }
        if (response.statusCode != 503 || wait == null) {
          return response.statusCode == 200 ? ServedHost.parse(response.body) : null;
        }
      }
      if (over) throw const HostNotStarted();
      wait!.starting?.call();
      await Future<void>.delayed(wait.every);
    }
  } on HostNotStarted {
    rethrow;
  } catch (_) {
    return null;
  } finally {
    deadline?.cancel();
    if (client == null) ask.close();
  }
}
