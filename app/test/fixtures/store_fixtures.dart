// What the store's tests share: repositories in a temporary directory, real PNG bytes, and an in-memory overlay manager
// for widget tests, which cannot wait on processes.
import 'dart:async';
import 'dart:convert';
import 'dart:io';
import 'dart:typed_data';

import 'package:canoa/profile/aos_support.dart';
import 'package:canoa/profile/overlays.dart';
import 'package:canoa/profile/profile.dart';
import 'package:canoa/profile/profile_home.dart';
import 'package:canoa/profile/skill_copies.dart';
import 'package:canoa/profile/project_trust.dart';
import 'package:coqui_aos/coqui_aos.dart' as aos;
import 'package:flutter_test/flutter_test.dart';

final hasGit = () {
  try {
    return Process.runSync('git', ['--version']).exitCode == 0;
  } on ProcessException {
    return false;
  }
}();

String git(String dir, List<String> args) {
  final result = Process.runSync('git', [
    '-c', 'user.name=Canoa Test', '-c', 'user.email=test@canoa.invalid', '-c', 'commit.gpgsign=false',
    '-c', 'core.autocrlf=false', '-c', 'init.defaultBranch=main', ...args,
  ], workingDirectory: dir);
  expect(result.exitCode, 0, reason: 'git ${args.join(' ')}: ${result.stderr}');
  return (result.stdout as String).trim();
}

/// A working repository and the bare one it pushes to: a catalog's or an overlay's source.
final class Repo {
  Repo(String root, String name) : work = Directory('$root/$name-work'), bare = '$root/$name.git' {
    work.createSync(recursive: true);
    git(work.path, ['init', '--quiet']);
    git(root, ['init', '--quiet', '--bare', bare]);
  }
  final Directory work;
  final String bare;

  /// The bare repository as a source location git takes, with `/` separators.
  String get location => bare.replaceAll(r'\', '/');

  void write(String path, Object content) {
    final file = File('${work.path}/$path');
    file.parent.createSync(recursive: true);
    if (content is String) {
      file.writeAsStringSync(content);
    } else {
      file.writeAsBytesSync(content as List<int>);
    }
  }

  void delete(String path) => File('${work.path}/$path').deleteSync();

  /// Commits everything and pushes it to `main`; the commit's id.
  String commit(String message) {
    git(work.path, ['add', '-A']);
    git(work.path, ['commit', '--quiet', '--allow-empty', '-m', message]);
    git(work.path, ['push', '--quiet', '--force', bare, 'HEAD:refs/heads/main']);
    return git(work.path, ['rev-parse', 'HEAD']);
  }
}

int _crc(List<int> bytes) {
  var crc = 0xffffffff;
  for (final byte in bytes) {
    crc ^= byte;
    for (var bit = 0; bit < 8; bit++) {
      crc = (crc & 1) != 0 ? (crc >> 1) ^ 0xedb88320 : crc >> 1;
    }
  }
  return crc ^ 0xffffffff;
}

List<int> _chunk(String type, List<int> data) {
  final body = [...ascii.encode(type), ...data];
  final length = ByteData(4)..setUint32(0, data.length);
  final crc = ByteData(4)..setUint32(0, _crc(body));
  return [...length.buffer.asUint8List(), ...body, ...crc.buffer.asUint8List()];
}

/// A real RGBA PNG of [width] by [height]: a disc of [color] on transparency, with a band of [accent] across it.
List<int> png(int width, int height, {int color = 0xff2e7d32, int accent = 0xfffbc02d}) {
  final header = ByteData(13)
    ..setUint32(0, width)
    ..setUint32(4, height)
    ..setUint8(8, 8)
    ..setUint8(9, 6);
  final raw = <int>[];
  for (var y = 0; y < height; y++) {
    raw.add(0);
    for (var x = 0; x < width; x++) {
      final dx = x - width / 2, dy = y - height / 2;
      final inside = dx * dx + dy * dy <= (width / 2.2) * (height / 2.2);
      final band = (y - height / 2).abs() < height / 10;
      final argb = !inside ? 0 : band ? accent : color;
      raw.addAll([(argb >> 16) & 0xff, (argb >> 8) & 0xff, argb & 0xff, (argb >> 24) & 0xff]);
    }
  }
  return [
    0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a,
    ..._chunk('IHDR', header.buffer.asUint8List()),
    ..._chunk('IDAT', ZLibCodec().encode(raw)),
    ..._chunk('IEND', const []),
  ];
}

/// A PNG header claiming [width] by [height], with no pixels: refused from the header before anything decodes it.
List<int> pngHeaderOnly(int width, int height) {
  final header = ByteData(13)
    ..setUint32(0, width)
    ..setUint32(4, height)
    ..setUint8(8, 8)
    ..setUint8(9, 6);
  return [0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a, ..._chunk('IHDR', header.buffer.asUint8List())];
}

/// An SVG with a script, which no name makes an icon.
const svg = '<svg xmlns="http://www.w3.org/2000/svg" width="64" height="64"><script>alert(1)</script></svg>\n';

/// A golden comparison that passes a difference of at most [tolerated], a fraction of the pixels: the test font's
/// edges are antialiased differently on Windows and on Linux, by up to about 1.6% of a page dense with text.
final class PlatformTolerant extends LocalFileComparator {
  PlatformTolerant(super.testFile, {this.tolerated = 0.02});
  final double tolerated;

  @override
  Future<bool> compare(Uint8List imageBytes, Uri golden) async {
    final result = await GoldenFileComparator.compareLists(imageBytes, await getGoldenBytes(golden));
    if (!result.passed && result.diffPercent > tolerated) {
      fail(await generateFailureOutput(result, golden, basedir));
    }
    result.dispose();
    return true;
  }
}

/// Files in memory by source: what a widget test's catalogs and overlays hold.
final class MemoryTree implements FetchedTree {
  MemoryTree(this.files, {this.commit = 'c0ffee0000000000000000000000000000000000'});
  final Map<String, List<int>> files;

  /// Every path read, in order.
  final reads = <String>[];

  /// The paths each call of [files] was given.
  final batches = <List<String>>[];
  @override
  final String commit;
  @override
  Future<TreeFile?> file(String path, {required int maxBytes}) async {
    reads.add(path);
    final bytes = files[path];
    if (bytes == null) return null;
    return (size: bytes.length, bytes: bytes.length > maxBytes ? null : bytes);
  }

  @override
  Future<List<String>?> directories(String path) async {
    final prefix = path.isEmpty ? '' : '$path/';
    final inside = [for (final name in files.keys) if (name.startsWith(prefix)) name.substring(prefix.length)];
    if (inside.isEmpty) return null;
    return {for (final name in inside) if (name.contains('/')) name.substring(0, name.indexOf('/'))}.toList();
  }

  @override
  Future<Map<String, TreeFile?>> readFiles(List<String> paths, {required int maxBytes}) async {
    batches.add(paths);
    return {for (final path in paths) path: await file(path, maxBytes: maxBytes)};
  }
}

/// Overlays and catalogs in memory, keyed by the repository and path a source names: checks, installs and removals
/// as [OverlayManager] defines them, with no git.
final class MemoryOverlays implements OverlayManager {
  MemoryOverlays({this.maxPlans});

  /// When set, the most plans this fake host keeps at once; older plans are dropped as the real host drops them.
  final int? maxPlans;

  /// Repository location to its files, path to bytes.
  final repos = <String, Map<String, List<int>>>{};
  final records = <String, InstalledOverlay>{};
  final installedFiles = <String, Map<String, List<int>>>{};
  final fetched = <String>[];
  final _plans = <OverlayUpdate>[];

  /// Optional per-overlay failure message or gate for [apply], and hooks for tests.
  final failApply = <String, String>{};
  Completer<void>? applyGate;
  void Function(OverlayUpdate update)? onCheck;
  void Function(OverlayUpdate update)? onApply;

  /// The overlays prepared, in order, and the failure the next preparation is to have.
  final prepared = <String>[];
  String? prepareFails;
  /// The catalog each check named, by the source it fetched (null: a source the person typed).
  final fetchedFrom = <String, String?>{};
  final _blobs = <String, List<int>>{};

  void put(String repo, Map<String, Object> files) => repos[repo] = {
    for (final MapEntry(:key, :value) in files.entries) key: value is String ? utf8.encode(value) : value as List<int>,
  };

  /// What the host says of each installed overlay's source; the overlays not named have none.
  final availability = <String, OverlayAvailability>{};
  var asked = 0, forced = 0;

  @override
  Future<Map<String, OverlayAvailability>> updates({bool refresh = false}) async {
    asked++;
    if (refresh) forced++;
    return Map.of(availability);
  }

  @override
  InstalledOverlay? installed(String name) => records[name];

  @override
  String directoryOf(String name) => '/home/overlays/$name';

  @override
  Future<OverlayUpdate> check(String name, GitOverlay source, {String? catalog}) async {
    fetched.add(source.spec);
    fetchedFrom[source.spec] = catalog;
    final all = repos[source.repo] ?? (throw const OverlayException('The source has no branch or tag of that name'));
    final prefix = source.path.isEmpty ? '' : '${source.path}/';
    final files = {
      for (final MapEntry(:key, :value) in all.entries)
        if (key.startsWith(prefix)) key.substring(prefix.length): value,
    };
    final digest = '${treeOfFiles(files).digest.digest}';
    if (source.pin case final pin? when !sameDigest(pin, digest)) throw const OverlayException('pin');
    final blobs = <String, String>{};
    for (final MapEntry(:key, :value) in files.entries) {
      final id = '${aos.Digest.of(Uint8List.fromList(value))}';
      _blobs[id] = value;
      blobs[key] = id;
    }
    final before = records[name];
    final old = before?.files ?? const {};
    final update = OverlayUpdate(
      name: name, source: source, from: before?.commit, fromSource: before?.source, fromDigest: before?.digest,
      commit: digest.substring(7, 47), digest: digest, files: blobs, skipped: const [],
      added: [for (final path in blobs.keys) if (!old.containsKey(path)) path],
      changed: [for (final MapEntry(:key, :value) in blobs.entries) if (old[key] case final blob? when blob != value) key],
      removed: [for (final path in old.keys) if (!blobs.containsKey(path)) path],
      manifest: switch (files['OVERLAY.md'] ?? files['overlay.cfg']) { final bytes? => utf8.decode(bytes), _ => null },
    );
    if (maxPlans case final cap?) {
      while (_plans.length >= cap) {
        _plans.removeAt(0);
      }
      _plans.add(update);
    }
    onCheck?.call(update);
    return update;
  }

  void _requirePlan(OverlayUpdate update) {
    final cap = maxPlans;
    if (cap == null) return;
    if (!_plans.contains(update)) {
      throw OverlayException('that plan was dropped because more than $cap plans were made for this key: check again');
    }
  }

  @override
  Future<Map<String, List<int>>> read(OverlayUpdate update) async {
    _requirePlan(update);
    return {for (final MapEntry(:key, :value) in update.files.entries) key: _blobs[value]!};
  }

  @override
  Future<InstalledOverlay> apply(OverlayUpdate update, {String? catalog}) async {
    _requirePlan(update);
    if (applyGate case final gate?) await gate.future;
    if (failApply[update.name] case final why?) throw OverlayException(why);
    final files = await read(update);
    _plans.remove(update);
    installedFiles[update.name] = files;
    availability.remove(update.name);
    onApply?.call(update);
    final before = records[update.name];
    return records[update.name] = InstalledOverlay(name: update.name, source: update.source.spec, commit: update.commit,
        digest: update.digest, files: update.files,
        catalog: catalog ?? (before?.source == update.source.spec ? before?.catalog : null));
  }

  @override
  Future<void> remove(String name) async {
    records.remove(name);
    installedFiles.remove(name);
  }

  @override
  Future<void> prepare(String name) async {
    if (prepareFails case final why?) throw OverlayException(why);
    prepared.add(name);
  }

  /// The trees [fetchCatalog] gave, by label.
  final trees = <String, MemoryTree>{};

  @override
  Future<FetchedTree> fetchCatalog(String label, GitOverlay source) async {
    fetched.add(source.spec);
    return trees[label] =
        MemoryTree(repos[source.repo] ?? (throw const OverlayException('The source has no branch or tag of that name')));
  }

  @override
  Future<void> removeCatalog(String label) async {}

  final discarded = <String>[];

  @override
  Future<void> discard(String name) async => discarded.add(name);

  /// What a skill's source holds, by the source as shown, and every source [fetchSkillFiles] was asked for.
  final skillSources = <String, List<(String, Uint8List)>>{};
  final skillFetches = <String>[];

  /// The skills fetched and accepted, by lower-case name.
  final skills = <String, SkillCopy>{};

  /// Puts the skill a source serves: [files] by path.
  void putSkill(String shown, Map<String, String> files) => skillSources[shown] = [
    for (final MapEntry(:key, :value) in files.entries) (key, Uint8List.fromList(utf8.encode(value))),
  ];

  @override
  Future<Map<String, SkillCopy>> skillCopies() async => Map.of(skills);

  /// Whether each fetch of a skill's files, in order, was made as the person's own (their git settings) or isolated.
  final skillFetchOwn = <bool>[];

  @override
  Future<List<(String, Uint8List)>> fetchSkillFiles(aos.Source source, {bool own = false}) async {
    skillFetches.add(source.shown());
    skillFetchOwn.add(own);
    return skillSources[source.shown()] ??
        (throw const OverlayException('The source has no such skill'));
  }

  /// What a scan of a source holds, by the repository it names, and every scan asked for as `repo@ref#path` with whether it was
  /// made as the person's own.
  final scans = <String, SkillScan>{};
  final scanned = <String>[];
  final scannedOwn = <bool>[];

  @override
  Future<SkillScan> scanSkills(String repo, {String? ref, String path = '', bool own = false}) async {
    scanned.add('$repo@${ref ?? 'HEAD'}#$path');
    scannedOwn.add(own);
    return scans[repo] ?? (throw const OverlayException('The source has no branch or tag of that name'));
  }

  /// What the directory lists for each query, and every query asked. A query with no entry is an answer the host refuses.
  final hits = <String, List<SkillHit>>{};
  final searched = <String>[];

  @override
  Future<List<SkillHit>> searchSkills(String query) async {
    searched.add(query);
    return hits[query] ?? (throw const OverlayException('Skill search is off: turn it on in Store settings'));
  }

  /// Skills (lower-case names) whose copy cannot be written.
  final failSave = <String>{};

  @override
  Future<void> saveSkill(SkillCopy copy) async {
    if (failSave.contains(skillKey(copy.name))) throw const FileSystemException('disk full');
    skills[skillKey(copy.name)] = copy;
  }

  @override
  Future<void> removeSkill(String name) async => skills.remove(skillKey(name));
}

/// A profile home over [MemoryOverlays], reading installed overlays from it.
final class MemoryHome implements ProfileHome {
  MemoryHome(this.overlays);
  @override
  final MemoryOverlays overlays;
  @override
  late final trust = ProjectTrust(read: () async => null, write: (_) async {});
  @override
  String get configDir => '/home';
  @override
  String get os => 'linux';
  @override
  String join(String dir, String relative) => '$dir/$relative';
  @override
  Future<String?> canonicalDirectory(String directory) async => directory;
  @override
  Future<List<int>?> readBytes(String path) async {
    // A file inside an installed overlay's folder, which is named by the overlay.
    for (final MapEntry(:key, :value) in overlays.installedFiles.entries) {
      final marker = '/$key/';
      final at = path.indexOf(marker);
      if (at >= 0) return value[path.substring(at + marker.length)];
    }
    return null;
  }

  @override
  Future<String?> readSecret(String path, {String? within}) async => null;
  @override
  Future<ReadTree> readTree(String directory, {int maxFiles = 4096, int maxBytes = 64 << 20}) async {
    final name = directory.split('/').last;
    return treeOfFiles(overlays.installedFiles[name] ?? const <String, List<int>>{});
  }
}
