// A browser provider with one granted agent that stands for the host of a webpage's sessions, which the panel's tests and the full
// page's share.
import 'dart:async';
import 'dart:convert';

import 'package:canoa/workspace/site_meta.dart';
import 'package:coqui_acp/page.dart';

final sitePeer = 'sha256:${'ab' * 32}';

// What the agent's host puts the folders under; the panel does not know it.
const siteDocuments = '/home/ana/Documents';

final class SiteAgent implements AcpPageAgent {
  @override
  String get id => 'agent-1';
  @override
  String get label => 'Desk';
  @override
  String? get peer => sitePeer;
  @override
  bool get verified => true;
}

/// A browser provider with one granted agent, which opens a session of its own for each `session/new` and notes what it was
/// asked. It stands for the host: a request that names a site gets a folder under its Documents, named in the answer, as the
/// real host does.
final class SiteProvider implements AcpPage {
  final agent = SiteAgent();

  /// The `cwd` and the site of each `session/new`, as the panel sent them.
  final asked = <({String cwd, String? site})>[];

  /// The folders the host made.
  final newFolders = <String>[];
  final loads = <({String id, String cwd, String? site})>[];

  /// Everything each `session/new` carried, as the agent's host read it.
  final sent = <String>[];

  /// The `_meta` each `initialize` carried, where the host reads the loadout and profile a session starts with.
  final initialized = <Map<String, Object?>>[];

  /// Whether the host leaves its folder out of its answer, as one that does not know the extension would.
  var forgets = false;
  var requests = 0;
  var _next = 0;

  @override
  Future<List<AcpPageAgent>> agents() async => [agent];

  @override
  Future<List<AcpPageAgent>> request({String? purpose, List<String> peers = const [], List<String> mcpOrigins = const [], bool permissions = false}) async {
    requests++;
    return [agent];
  }

  @override
  Future<AcpPageConnection> connect(AcpPageAgent agent) async => SiteConnection(this);

  @override
  dynamic noSuchMethod(Invocation invocation) => super.noSuchMethod(invocation);
}

final class SiteConnection implements AcpPageConnection {
  SiteConnection(this.owner);
  final SiteProvider owner;
  final _incoming = StreamController<String>();

  @override
  AcpPageAgent get agent => owner.agent;
  @override
  Stream<String> get messages => _incoming.stream;
  @override
  Future<void> close() async {
    if (!_closed.isCompleted) _closed.complete('closed');
    await _incoming.close();
  }
  @override
  Future<String> get closed => _closed.future;
  final _closed = Completer<String>();

  @override
  Future<void> send(String message) async {
    final request = jsonDecode(message) as Map<String, dynamic>;
    final id = request['id'];
    if (id == null || request['method'] == null) return;
    final params = request['params'] as Map<String, dynamic>? ?? const {};
    Object? result = <String, Object?>{};
    switch (request['method']) {
      case 'initialize':
        owner.initialized.add((params['_meta'] as Map?)?.cast<String, Object?>() ?? const {});
        result = {'protocolVersion': 1, 'agentCapabilities': {'loadSession': true}, 'agentInfo': {'name': 'site-agent', 'version': '1.0.0'}};
      case 'session/new':
        final site = ((params['_meta'] as Map<String, dynamic>?)?[siteMeta] as Map<String, dynamic>?)?['site'] as String?;
        owner.asked.add((cwd: params['cwd'] as String, site: site));
        owner.sent.add(jsonEncode(params));
        final number = ++owner._next;
        final session = 'p$number';
        result = {'sessionId': session};
        if (site != null && !owner.forgets) {
          final made = '00000000-0000-4000-8000-${number.toString().padLeft(12, '0')}';
          final folder = '$siteDocuments/Canoa/scratch/$site/$made';
          owner.newFolders.add(folder);
          result = {'sessionId': session, '_meta': {siteMeta: {'site': site, 'id': made, 'folder': folder}}};
        }
      case 'session/load':
        final site = ((params['_meta'] as Map<String, dynamic>?)?[siteMeta] as Map<String, dynamic>?)?['site'] as String?;
        owner.loads.add((id: params['sessionId'] as String, cwd: params['cwd'] as String, site: site));
    }
    _incoming.add(jsonEncode({'jsonrpc': '2.0', 'id': id, 'result': result}));
  }
}
