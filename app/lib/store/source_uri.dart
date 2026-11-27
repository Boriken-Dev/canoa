/// What a person types as a catalog's source, written as the full URI canoa.cfg holds, and the places a tree of files is read from.
///
/// A path becomes a `file:` URI (`git+file:` for a type read out of a repository), `owner/repo` and a GitHub or GitLab address
/// become the `git+https` address of the repository (a tree address keeps its folder and ref), and anything with a scheme is left as
/// typed. A source follows its ref, a branch or a tag, and with none the repository's default branch; a commit is fixed only when
/// the person writes one.
library;

import 'skill_sources.dart';

final _scheme = RegExp(r'^[A-Za-z][A-Za-z0-9+.-]+:');
final _drive = RegExp(r'^[A-Za-z]:[\\/]');
final _ownerRepo = RegExp(r'^[A-Za-z0-9][A-Za-z0-9_.-]*/[A-Za-z0-9][A-Za-z0-9_.-]*$');
final _tree = RegExp(
  r'^https?://(?:www\.)?(github\.com|gitlab\.com)/([^/\s?#]+)/([^/\s?#]+?)(?:\.git)?(?:/(?:-/)?(?:tree|blob)/([^/\s?#]+)(?:/([^\s?#]*))?)?/?$',
);
final _shorthand = RegExp(r'^([\w.-]+)@([\w.-]+):(?!//)(.+)$');

/// The Store types read out of a git repository: a folder of overlays, of skills, a catalog of extensions.
const _repositoryTypes = {'overlays', 'skills', 'extensions'};

/// Whether the Store type [type] reads its sources out of a git repository.
bool readsRepositories(String type) => _repositoryTypes.contains(type);

/// A `file:` URI of [path] on this computer.
String fileUri(String path) {
  final slashed = path.replaceAll('\\', '/');
  final encoded = _encode(slashed);
  if (encoded.startsWith('//')) return 'file:$encoded';
  return encoded.startsWith('/') ? 'file://$encoded' : 'file:///$encoded';
}

String _encode(String text) => text
    .replaceAll('%', '%25')
    .replaceAll(' ', '%20')
    .replaceAll('#', '%23')
    .replaceAll('?', '%3F');

/// A repository of git, at a ref, and a folder of it: what a `git+` URI names.
final class GitUri {
  const GitUri({required this.repo, this.ref, this.path = ''});

  /// The address git takes (`https://host/owner/repo.git`, `ssh://git@host/owner/repo.git`, `file:///folder`).
  final String repo;

  /// The branch, tag or commit; null follows the repository's default branch.
  final String? ref;

  /// The folder or file of the repository, `/`-separated with no slash at its ends; empty is the root.
  final String path;

  /// Whether the repository is on this computer.
  bool get local => repo.toLowerCase().startsWith('file:');

  /// Reads [uri]. Throws [FormatException] saying what is wrong, never quoting a credential.
  static GitUri parse(String uri) {
    final text = uri.trim();
    if (RegExp(r'[\u0000- \u007f]').hasMatch(text)) throw const FormatException('A source is one line of text with no space in it');
    if (!text.toLowerCase().startsWith('git+')) {
      throw const FormatException('A git source is git+https://host/owner/repo.git[!/folder][?ref=REV]');
    }
    final rest = text.substring(4);
    if (RegExp(r'^[a-z]+://[^/?#]*:[^/?#@]*@', caseSensitive: false).hasMatch(rest)) {
      throw const FormatException('A source with a password in it is not kept: use a credential helper');
    }
    final hash = rest.indexOf('#');
    final body = hash < 0 ? rest : rest.substring(0, hash);
    final question = body.indexOf('?');
    final location = question < 0 ? body : body.substring(0, question);
    final query = question < 0 ? '' : body.substring(question + 1);
    String? ref;
    for (final pair in query.split('&')) {
      if (pair.startsWith('ref=') && pair.length > 4) ref = Uri.decodeComponent(pair.substring(4));
    }
    final bang = location.indexOf('!/');
    final repo = bang < 0 ? location : location.substring(0, bang);
    final path = bang < 0 ? '' : Uri.decodeComponent(location.substring(bang + 2)).replaceAll(RegExp(r'^/+|/+$'), '');
    if (!RegExp(r'^(https?|ssh|git|file)://', caseSensitive: false).hasMatch(repo)) {
      throw const FormatException('The repository is an address starting https://, ssh:// or file:// after git+');
    }
    if (ref != null && (ref.startsWith('-') || ref.contains('..') || RegExp(r'[\s~^:?*\[\\]').hasMatch(ref))) {
      throw const FormatException('That is not a branch, tag or commit');
    }
    if (path.isNotEmpty && !path.split('/').every((part) => part.isNotEmpty && part != '.' && part != '..' && !part.contains('\\'))) {
      throw const FormatException('A folder of a repository is a relative path with no .. in it');
    }
    return GitUri(repo: repo, ref: ref, path: path);
  }

  /// The URI of this place, [extra] being further query pairs written after `ref`.
  String uri({String extra = ''}) {
    final folder = path.isEmpty ? '' : '!/${_encode(path)}';
    final query = [if (ref != null) 'ref=${_encode(ref!)}', if (extra.isNotEmpty) extra].join('&');
    return 'git+$repo$folder${query.isEmpty ? '' : '?$query'}';
  }

  /// An overlay's source as the specification writes it (`<repository>@<ref>#<folder>`, a repository as git takes it, or a folder
  /// on this computer) as the URI the content sources read it through.
  static String fromAos(String repo, String ref, String path) {
    var address = repo;
    if (!address.contains('://')) {
      final scp = _shorthand.firstMatch(address);
      if (scp != null && !_drive.hasMatch(address) && !address.startsWith('/') && !address.startsWith('.')) {
        address = 'ssh://${scp.group(1)}@${scp.group(2)}/${scp.group(3)!.replaceAll(RegExp(r'^/+'), '')}';
      } else {
        address = fileUri(address);
      }
    }
    return GitUri(repo: address, ref: ref, path: path).uri();
  }
}

/// [typed] as the URI to write for a source of the Store type [type]. The Add form reads the result against the schemes the host
/// offers; a text it cannot make a URI of is left as typed, for the host to refuse in its own words.
String sourceUri(String typed, {required String type}) {
  final text = typed.trim();
  if (text.isEmpty) return text;
  final repositories = readsRepositories(type);
  if (type == 'skills') {
    try {
      return SkillSource.parse(text).spec;
    } on FormatException {
      return text;
    }
  }
  final site = _tree.firstMatch(text);
  if (site != null) {
    final path = site.group(5);
    final folder = path == null ? '' : path.replaceAll(RegExp(r'/+$'), '');
    return GitUri(repo: 'https://${site.group(1)}/${site.group(2)}/${site.group(3)}.git', ref: site.group(4), path: folder).uri();
  }
  if (text.toLowerCase().startsWith('git+')) return text;
  if (_drive.hasMatch(text) || text.startsWith('/') || text.startsWith(r'\\')) {
    return repositories ? 'git+${fileUri(text)}' : fileUri(text);
  }
  if (text.toLowerCase().startsWith('file:')) return repositories ? 'git+$text' : text;
  if (repositories) {
    final shorthand = _shorthand.firstMatch(text);
    if (shorthand != null && !_scheme.hasMatch(text)) {
      return 'git+ssh://${shorthand.group(1)}@${shorthand.group(2)}/${shorthand.group(3)!.replaceAll(RegExp(r'^/+'), '')}';
    }
    if (RegExp(r'^(ssh|git)://', caseSensitive: false).hasMatch(text)) return 'git+$text';
    if (RegExp(r'^https?://.+\.git$', caseSensitive: false).hasMatch(text)) return 'git+$text';
  }
  if (_scheme.hasMatch(text)) return text;
  if (_ownerRepo.hasMatch(text)) return 'git+https://github.com/$text.git';
  return text;
}

/// The scheme of [uri], lower-cased, or null for a text that is a path or names none.
String? schemeOf(String uri) {
  final match = RegExp(r'^([A-Za-z][A-Za-z0-9+.-]+):').firstMatch(uri.trim());
  return match?.group(1)?.toLowerCase();
}

/// Whether [text] is a whole commit id, 40 or 64 hexadecimal digits.
bool isCommitId(String text) => RegExp(r'^(?:[0-9a-fA-F]{40}|[0-9a-fA-F]{64})$').hasMatch(text);

/// The `ref` [uri] names, or null when it follows the repository's default branch (or the scheme has no revisions).
String? refOf(String uri) {
  final text = uri.trim();
  final hash = text.indexOf('#');
  final body = hash < 0 ? text : text.substring(0, hash);
  final question = body.indexOf('?');
  if (question < 0) return null;
  for (final pair in body.substring(question + 1).split('&')) {
    if (pair.startsWith('ref=') && pair.length > 4) return Uri.decodeComponent(pair.substring(4));
  }
  return null;
}

/// Whether [uri] is fixed to a commit the person chose, which a source otherwise never is: it follows its branch or tag.
bool isPinnedUri(String uri) => switch (refOf(uri)) {
  final ref? => isCommitId(ref),
  null => false,
};

/// [uri] with its `ref` set to [ref], or with none when [ref] is null (the default branch); every other part is kept as written.
String withRef(String uri, String? ref) {
  final text = uri.trim();
  final hash = text.indexOf('#');
  final tail = hash < 0 ? '' : text.substring(hash);
  final body = hash < 0 ? text : text.substring(0, hash);
  final question = body.indexOf('?');
  final head = question < 0 ? body : body.substring(0, question);
  final pairs = [
    if (question >= 0)
      for (final pair in body.substring(question + 1).split('&'))
        if (pair.isNotEmpty && !pair.startsWith('ref=')) pair,
    if (ref != null) 'ref=${_encode(ref)}',
  ];
  return '$head${pairs.isEmpty ? '' : '?${pairs.join('&')}'}$tail';
}
