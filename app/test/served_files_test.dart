// What a web page does with its own host, through the app's own client code over the control channel the page reaches after
// pairing: choose a folder in the user's home, start a session of the scripted agent in it, change its model and effort, install an
// overlay from a local catalog through the store's code, select it, and reopen the session from the host's list after a reload.
// The page's side of the key proof is the web_peer example, since the Dart VM has no WebCrypto.
//
// CANOA_TEST_HOST names a built canoa, with its examples (stdio_agent, web_peer) in examples/ beside it, as
// `cargo build -p canoa-host --bin canoa --examples` leaves them; CANOA_TEST_METHOD (`noise` or `webcrypto`) is the method the host
// proves by, `noise` unless set. Without CANOA_TEST_HOST, or without git on PATH, the tests are skipped.
@Timeout(Duration(minutes: 4))
library;

import 'dart:async';
import 'dart:convert';
import 'dart:io';

import 'package:canoa/acp/client.dart';
import 'package:canoa/acp/connect.dart';
import 'package:canoa/acp/served_host.dart';
import 'package:canoa/auth/peer_proof.dart';
import 'package:canoa/config/canoa_config.dart';
import 'package:canoa/config/connection.dart';
import 'package:canoa/desktop/control_client.dart';
import 'package:canoa/desktop/host_control.dart';
import 'package:canoa/desktop/host_tool_io.dart';
import 'package:canoa/ledger/host_ledger_backend.dart';
import 'package:canoa/ledger/session_ledger.dart';
import 'package:canoa/permissions/permission_rules.dart';
import 'package:canoa/served/host_state.dart';
import 'package:canoa/profile/profile.dart' show GitOverlay;
import 'package:canoa/profile/report.dart';
import 'package:canoa/served/control_overlays.dart';
import 'package:canoa/served/host_config.dart';
import 'package:canoa/served/host_files.dart';
import 'package:canoa/served/served_control.dart';
import 'package:canoa/store/contents_reader.dart';
import 'package:canoa/store/control_data.dart' show ControlContentsReader;
import 'package:canoa/store/source_uri.dart' show GitUri, fileUri;
import 'package:canoa/store/store.dart';
import 'package:canoa/store/store_settings.dart';
import 'package:flutter_test/flutter_test.dart';

import 'fixtures/catalog_standin.dart' show loadCatalog;
import 'fixtures/examples.dart';
import 'fixtures/host_sandbox.dart';
import 'fixtures/store_fixtures.dart';
import 'fixtures/web_peer_bridge.dart';
import 'fixtures/host_list.dart';

final String? _hostBinary = switch (Platform.environment['CANOA_TEST_HOST']) {
  final String path when path.isNotEmpty => File(path).absolute.path,
  _ => null,
};

const _grants = [
  'ledger.read', 'ledger.write', 'folders', 'config.read', 'config.write', 'config.write.sessions', 'upload', 'host.restart', 'overlay.read', 'overlay.write', 'state',
];

/// `canoa serve` as a supervisor runs it: started again, on the same configuration and home, when it ends with the status a
/// restart asks for.
final class _Host {
  _Host(this.sandbox, this.config, this.home, this.method);

  final HostSandbox sandbox;
  Directory get dir => sandbox.dir;
  final File config;
  final String home;
  final String method;
  late Process process;
  final urls = <String, String>{};
  late String peer;
  final _output = <String>[];

  Future<void> start() async {
    process = await sandbox.startProcess(
      _hostBinary!,
      ['serve', '--config', config.path, '--method', method],
      peerHome: '${dir.path}/peers',
      config: config.path,
      overrides: {'HOME': home, 'USERPROFILE': home},
    );
    process.stderr.transform(utf8.decoder).listen(stderr.write);
    final ready = Completer<void>();
    process.stdout.transform(utf8.decoder).transform(const LineSplitter()).listen((line) {
      _output.add(line);
      final entry = jsonDecode(line) as Map<String, dynamic>;
      if (entry['name'] is String) {
        urls[entry['name'] as String] = entry['url'] as String;
        peer = entry['peer'] as String;
      }
      if (entry['ready'] == true && !ready.isCompleted) ready.complete();
    });
    await ready.future.timeout(const Duration(seconds: 60));
  }

  /// Waits for the host to end by itself and starts it again; the status it ended with.
  Future<int> restarted() async {
    final status = await process.exitCode.timeout(const Duration(seconds: 60));
    await start();
    return status;
  }

  Future<ProcessResult> command(List<String> args) => sandbox.runProcess(
    _hostBinary!,
    args,
    peerHome: '${dir.path}/peers',
    config: config.path,
    overrides: {'HOME': home, 'USERPROFILE': home},
  );

  Future<void> stop() async {
    process.kill();
    await process.exitCode;
  }
}

String _listing(_Host host, PeerMethod method) => hostList({
  'peer': host.peer,
  'method': method.id,
  'entries': [
    for (final MapEntry(:key, :value) in host.urls.entries) {'name': key, 'kind': key == '@control' ? 'control' : 'agent', 'url': value},
  ],
});

void main() {
  final skip = _hostBinary == null
      ? 'CANOA_TEST_HOST names a built canoa'
      : exampleMissing('web_peer') ?? exampleMissing('stdio_agent') ?? (hasGit ? null : 'git is not on PATH');
  late HostSandbox sandbox;
  late Directory dir;
  late _Host host;
  late WebPeerBridge browser;
  late PeerMethod method;
  late String home;
  late Repo team;
  late ServedHost served;
  late String browserId;

  Future<VerifiedPeer> prove(channel, expected) => provePeer(browser, channel, expected, method: method);

  final opened = <HostControl>[];

  /// A link to the control channel, closed when the test ends: the host holds only so many at once.
  HostControl control() {
    final made = servedControl(served, verify: prove);
    opened.add(made);
    return made;
  }

  Future<VerifiedAgent> connectScripted({Map<String, Object?> meta = const {}}) => connectVerifiedAcp(
    chatEndpoints(webSocket: host.urls['scripted']!),
    expectedPeerId: host.peer,
    verifyPeer: prove,
    initializeMeta: meta,
  );

  setUpAll(() async {
    if (skip != null) return;
    sandbox = await HostSandbox.start(prefix: 'canoa-served-', withGit: true);
    dir = sandbox.dir;
    final root = sandbox.root;
    home = sandbox.homeDir;
    Directory('$home/projects/app').createSync(recursive: true);
    team = Repo('$home/repos', 'team')
      ..write('catalog.toml', '[overlays.docs-tools]\nsource = "./overlays/docs-tools"\n\n[overlays.docs-tools.about]\nsummary = "Docs tools."\n')
      ..write('overlays/docs-tools/overlay.cfg', '[env]\nDOCS = "one"\n')
      ..commit('catalog');
    browser = await WebPeerBridge.start();
    method = PeerMethod.parse(Platform.environment['CANOA_TEST_METHOD'] ?? 'noise');
    browserId = await browser.localId(method);
    final agent = jsonEncode(exampleBinary('stdio_agent'));
    final config = File('$root/cfg/canoa.cfg')..createSync(recursive: true);
    config.writeAsStringSync('''
[store.overlays.catalogs]
boriken = false

[store.skills.catalogs]
anthropics = false

[host.control]
listen = "127.0.0.1:${await freeLoopbackPort()}"
grants = { ${jsonEncode(browserId)} = ${jsonEncode(_grants)} }

[host.agents.scripted]
program = $agent
args = ["--scripted"]
listen = "127.0.0.1:${await freeLoopbackPort()}"
working_roots = [${jsonEncode(home)}]
peers = [${jsonEncode(browserId)}]
''');
    host = _Host(sandbox, config, home, method.id);
    await host.start();
    served = ServedHost.parse(_listing(host, method))!;
    // The page's key is turned away until the person accepts it on the host.
    await expectLater(HostFiles(control()).listFolders(), throwsA(anything));
    final accepted = await host.command(['accept', browserId]);
    expect(accepted.exitCode, 0, reason: '${accepted.stderr}');
  });

  tearDown(() async {
    for (final each in opened) {
      await each.close();
    }
    opened.clear();
  });

  tearDownAll(() async {
    if (skip != null) return;
    browser.kill();
    await host.stop();
    await sandbox.close();
  });

  test('the list the host serves names its control channel apart from its agents', () {
    expect(served.control?.url, host.urls['@control']);
    expect([for (final entry in served.entries) entry.name], ['scripted']);
  }, skip: skip);

  test('a folder is chosen in the home and the working roots, and nothing outside them is listed', () async {
    final files = HostFiles(control());
    final places = await files.listFolders();
    expect(places.path, isNull);
    // The host writes a path as the machine does: with backslashes on Windows.
    String same(String? path) => path!.replaceAll(r'\', '/');
    expect(places.entries.map((place) => same(place.path)), [home]);
    final inHome = await files.listFolders(path: places.entries.single.path);
    expect(same(inHome.path), home);
    expect(inHome.entries.map((entry) => entry.name), contains('projects'));
    final nested = await files.listFolders(path: inHome.entries.firstWhere((entry) => entry.name == 'projects').path);
    expect(nested.entries.map((entry) => entry.name), ['app']);
    expect(same(nested.parent), home);
    await expectLater(files.listFolders(path: dir.parent.path), throwsA(isA<ControlFailed>()));
    await expectLater(files.listFolders(path: '$home/../'), throwsA(isA<ControlFailed>()));
  }, skip: skip);

  test('drafts, the layout and the permission rules are kept by the host and are there when the page loads again', () async {
    final first = HostState(control());
    expect(await first.available(), isTrue);
    final id = '0123456789abcdef';
    final image = List<int>.generate(1024 * 1024 + 7, (index) => (index * 7) % 251);
    final blob = '${List.filled(64, 'a').join()}.bin';
    final drafts = HostDraftBackend(first);
    await drafts.write(id, '{"text":"half written"}');
    await drafts.writeBlob(id, blob, image);
    await HostLayoutStore(first).write('{"section":"files"}');
    final rules = PermissionRules(HostDocumentBackend(first, 'permissions.json'), log: HostRuleLog(first));
    await rules.load();
    final made = rules.add(source: 'Claude', folder: '$home/projects/app', kind: 'command', type: RuleType.command, value: 'git status');
    expect(made, isNotNull);
    await rules.flush();

    // A page loaded again, in another browser: a new link and new objects, with nothing but the host in common.
    final second = HostState(control());
    final again = HostDraftBackend(second);
    expect(await again.ids(), [id]);
    expect(await again.read(id), '{"text":"half written"}');
    expect(await again.blobs(id), [blob]);
    expect(await again.readBlob(id, blob), image);
    expect(await HostLayoutStore(second).read(), '{"section":"files"}');
    final loaded = PermissionRules(HostDocumentBackend(second, 'permissions.json'), log: HostRuleLog(second));
    await loaded.load();
    expect([for (final rule in loaded.rules) rule.value], ['git status']);
    expect(await second.getText('permissions-log.jsonl'), contains(made!.id));
    await again.remove(id);
    expect(await again.ids(), isEmpty);
    expect(await again.read(id), isNull);
  }, skip: skip);

  test('a file is uploaded to the host within its limit, and removed', () async {
    final files = HostFiles(control());
    final sent = await files.upload('notes.txt', utf8.encode('hello'));
    expect(File(sent.path).readAsStringSync(), 'hello');
    // A file larger than one message goes in chunks and arrives whole.
    final large = List<int>.generate(2 * 1024 * 1024 + 5, (index) => index % 251);
    final progress = <int>[];
    final big = await files.upload('large.bin', large, progress: progress.add);
    expect(File(big.path).readAsBytesSync(), large);
    expect(progress.length, greaterThan(1));
    expect(progress.last, large.length);
    expect(await files.removeUpload(big.path), isTrue);
    final empty = await files.upload('empty.txt', const []);
    expect(File(empty.path).lengthSync(), 0);
    expect(await files.removeUpload(empty.path), isTrue);
    expect(sent.name, endsWith('notes.txt'));
    expect(await files.removeUpload(sent.path), isTrue);
    expect(File(sent.path).existsSync(), isFalse);
    await expectLater(files.upload('big.bin', List.filled(9 * 1024 * 1024, 1)), throwsA(isA<ControlFailed>()));
    final left = Directory('${host.dir.path}/peers/control/uploads');
    expect(left.existsSync() ? left.listSync(recursive: true).whereType<File>() : const <File>[], isEmpty,
        reason: 'a file the host refused part-way is not kept');
  }, skip: skip);

  test('a session starts in the chosen folder, answers, changes its model and effort, and is reopened from the host\'s list after a reload',
      () async {
    final control1 = control();
    final folder = '$home/projects/app';
    final client = await connectScripted();
    final opened = await client.openSession(cwd: folder);
    final written = StringBuffer();
    final listening = client.updates.listen((update) {
      if (update.kind == 'agent_message_chunk') written.write(update.text ?? '');
    });
    await client.prompt(opened.id, 'hello');
    await Future<void>.delayed(const Duration(milliseconds: 100));
    await listening.cancel();
    expect(written.toString(), isNotEmpty, reason: 'the scripted agent answered');

    // Model and effort are the agent's config options, changed while it runs.
    final options = opened.raw['configOptions'] as List<dynamic>;
    String? other(String id) {
      final option = options.cast<Map<String, dynamic>>().firstWhere((option) => option['id'] == id);
      final values = [for (final value in option['options'] as List<dynamic>) (value as Map<String, dynamic>)['value'] as String];
      return values.firstWhere((value) => value != option['currentValue']);
    }
    for (final id in ['model', 'effort']) {
      final value = other(id)!;
      final changed = await client.setConfigOption(opened.id, id, value);
      final now = (changed['configOptions'] as List<dynamic>).cast<Map<String, dynamic>>().firstWhere((option) => option['id'] == id);
      expect(now['currentValue'], value, reason: id);
    }

    // The session is kept in the host's list, in the host's home, and read again by a page that loads afterwards.
    final ledger = SessionLedger(HostLedgerBackend.over(control1));
    await ledger.load();
    ledger.record(
      peerId: host.peer, sessionId: opened.id, entry: 'scripted', place: SessionPlace.host, cwd: folder, title: 'Fix calc',
      endpoint: host.urls['scripted'], method: method.id,
    );
    await ledger.flush();
    await client.close();
    await control1.close();

    final reloaded = SessionLedger(HostLedgerBackend.over(control()));
    await reloaded.load();
    final kept = reloaded.find(host.peer, opened.id);
    expect(kept, isNotNull, reason: 'the host kept it');
    expect(kept!.cwd, folder);
    expect(kept.title, 'Fix calc');
    final again = await connectScripted();
    final reopened = await again.reopenSession(opened.id, cwd: kept.cwd!);
    expect(reopened.id, opened.id);
    await again.close();
  }, skip: skip);

  test('a directory of overlays is a catalog through the host, as it is from git directly', () async {
    final overlays = ControlOverlayManager(control());
    GitOverlay at(String path) => CanoaConfig.parse('[store.overlays.catalogs]\ndirs = "${GitUri.fromAos(team.location, 'main', path)}"\n').catalogs['dirs']!;
    final source = at('overlays');
    final loaded = await loadCatalog(overlays, 'dirs', source, const StoreSettings());
    expect(loaded.problem, isNull);
    expect(loaded.catalog!.entries.keys, ['docs-tools']);
    expect(displaySource(loaded.catalog!.entries['docs-tools']!.source), '${fileUri(team.location)}@main#overlays/docs-tools');
    final preview = await previewOverlay(overlays, 'docs-tools', installSource(loaded.catalog!.entries['docs-tools']!),
        os: 'linux');
    expect(preview.update.added, ['overlay.cfg']);
    await overlays.discard('docs-tools');
    expect((await loadCatalog(overlays, 'dirs', at('icons'), const StoreSettings())).problem,
        'It has no file icons at that commit');
    await overlays.removeCatalog('dirs');
  }, skip: skip);

  test('the host reads what a batch of entries provides, and one it cannot read is noted against it', () async {
    final reader = ControlContentsReader(control(), os: 'linux');
    final source = fileUri(team.location);
    final answers = await reader.read([
      ContentsRequest(id: 'a', kind: 'overlay', name: 'docs-tools', repo: source, ref: 'main', path: 'overlays/docs-tools'),
      ContentsRequest(id: 'b', kind: 'overlay', name: 'gone', repo: source, ref: 'nowhere'),
    ]);
    final read = answers['a']!.contents!;
    expect(read.generated, isFalse);
    expect(read.digest, startsWith('sha256:'));
    expect(answers['b']!.problem, isNotNull);
    expect(answers['b']!.contents, isNull);
  }, skip: skip);

  test('a page saves, renames and removes a connection in canoa.cfg on the host, and the host refuses one that holds a credential', () async {
    final files = HostFiles(control());
    final store = HostConfigStore(files);
    final desk = Connection(
      name: 'Desk',
      kind: ConnectionKind.canoa,
      address: 'https://desk.example:7800',
      peer: 'sha256:${'ab' * 32}',
      method: 'noise',
      transport: ConnectionTransport.websocket,
    );
    var current = await store.load();
    expect(current.connections, isEmpty);
    expect(await store.save(current.withConnection(desk)), isFalse, reason: 'the host reads no connection at start');
    expect(File(host.config.path).readAsStringSync(), contains('desk.example'));
    current = await store.load();
    expect(current.connections.single.address, 'https://desk.example:7800');
    await store.save(current.withConnection(desk.renamed('Desk upstairs'), replacing: 'Desk'));
    expect([for (final each in (await store.load()).connections) each.name], ['Desk upstairs']);
    await store.save((await store.load()).withoutConnection('Desk upstairs'));
    expect((await store.load()).connections, isEmpty);
    expect(File(host.config.path).readAsStringSync(), isNot(contains('desk.example')));

    // The page's own check is not the host's: a table written around it is refused by the host, and nothing is written.
    final before = File(host.config.path).readAsStringSync();
    for (final address in ['https://me:secret@desk.example', 'wss://me@desk.example/acp']) {
      await expectLater(
        files.configSet('connections', {'Desk': {...desk.toTable(), 'address': address}}),
        throwsA(isA<ControlFailed>().having((error) => error.code, 'code', -32002)),
      );
    }
    await expectLater(
      files.configSet('connections', {'Desk': {...desk.toTable(), 'token': 'abc'}}),
      throwsA(isA<ControlFailed>().having((error) => error.code, 'code', -32002)),
    );
    expect(File(host.config.path).readAsStringSync(), before);
  }, skip: skip);

  test('an overlay is installed from a local catalog through the store, selected, and reaches the next session', () async {
    final overlays = ControlOverlayManager(control());
    final files = HostFiles(control());
    final config = HostConfigStore(files);
    var current = await config.load();
    expect(current.overlays, isEmpty);

    // The app offers its default catalog unless the table turns it off, and reading that one is a dial out.
    final catalogs = CanoaConfig.parse('[store.overlays.catalogs]\nboriken = false\nteam = "${GitUri.fromAos(team.location, 'main', 'catalog.toml')}"\n');
    final listing = StoreListing([
      for (final MapEntry(key: label, value: source) in catalogs.catalogs.entries)
        await loadCatalog(overlays, label, source, const StoreSettings()),
    ]);
    final entry = listing.choose('team/docs-tools').entry;
    final preview = await previewOverlay(overlays, installName(entry), installSource(entry), os: 'linux', catalog: 'team');
    expect(preview.update.added, ['overlay.cfg']);
    expect(overlays.installed('docs-tools'), isNull, reason: 'a preview installs nothing');
    current = await installPreview(overlays, current, preview, catalog: 'team');
    final installed = overlays.installed('docs-tools')!;
    expect(installed.digest, preview.update.digest);
    expect(installed.catalog, 'team');
    // What the host wrote is what the host reads: the folder, with the digest the preview showed.
    expect(File('${host.config.parent.path}/overlays/docs-tools/overlay.cfg').readAsStringSync(), contains('DOCS'));

    // Selecting it is canoa.cfg's [overlays], written by table; the host reads it again for the next session, with no restart.
    expect(await config.save(current), isFalse, reason: 'no restart is needed for [overlays]');
    expect(File(host.config.path).readAsStringSync(), contains('docs-tools'));
    expect(File(host.config.path).readAsStringSync(), contains('[host.control]'), reason: 'the tables it does not edit stay');

    // The overlays folder is the host's: a page that loads afterwards reads what is installed and what is selected.
    final after = ControlOverlayManager(control());
    await after.refresh();
    expect(after.installed('docs-tools')?.digest, preview.update.digest);
    expect((await HostConfigStore(HostFiles(control())).load()).overlays.keys, ['docs-tools']);

    final client = await connectScripted(meta: {overlaysMeta: ['docs-tools']});
    final opened = await client.openSession(cwd: '$home/projects/app');
    final report = hostProfileOf((opened.raw['_meta'] as Map<String, dynamic>)[hostProfileMeta], fallback: 'scripted');
    expect(report?.report.items.map((item) => item.key), contains('env.DOCS'), reason: 'the overlay reached the session');
    await client.close();

    // And it goes the same way: removed through the store, and no longer selected.
    final withoutIt = await removeInstalled(after, current, 'docs-tools', installSource(entry));
    expect(withoutIt.overlays, isEmpty);
    expect(after.installed('docs-tools'), isNull);
  }, skip: skip);
}
