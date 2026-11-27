// What a person types as a catalog's source, written as the full URI canoa.cfg holds.
import 'package:canoa/config/catalog_specs.dart';
import 'package:canoa/store/source_uri.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  test('a path becomes a file URI, with its backslashes and spaces written', () {
    expect(sourceUri(r'D:\models\whisper list.json', type: 'whisper'), 'file:///D:/models/whisper%20list.json');
    expect(sourceUri('C:/x/y.json', type: 'whisper'), 'file:///C:/x/y.json');
    expect(sourceUri('/home/me/models.json', type: 'whisper'), 'file:///home/me/models.json');
    expect(sourceUri(r'\\host\share\m.json', type: 'whisper'), 'file://host/share/m.json');
  });

  test('owner/repo and a GitHub address become the git address of the repository, keeping the folder and the ref', () {
    expect(sourceUri('anthropics/skills', type: 'whisper'), 'git+https://github.com/anthropics/skills.git');
    expect(sourceUri('https://github.com/owner/repo', type: 'whisper'), 'git+https://github.com/owner/repo.git');
    expect(sourceUri('https://github.com/owner/repo.git', type: 'whisper'), 'git+https://github.com/owner/repo.git');
    expect(sourceUri('https://github.com/owner/repo/tree/dev/models/base', type: 'whisper'), 'git+https://github.com/owner/repo.git!/models/base?ref=dev');
    expect(sourceUri('https://github.com/owner/repo/blob/main/catalog.json', type: 'whisper'), 'git+https://github.com/owner/repo.git!/catalog.json?ref=main');
  });

  test('anything with a scheme is left as typed', () {
    for (final typed in ['https://example.org/c.json', 'hf://owner/name?ref=main', 'git+https://h/o/r.git!/c.toml', 'data:,x', 'file:///C:/x']) {
      expect(sourceUri(typed, type: 'whisper'), typed);
    }
    expect(sourceUri('  ', type: 'whisper'), '');
    expect(sourceUri('relative/name.json/more', type: 'whisper'), 'relative/name.json/more');
  });

  test('an entry that names a generator is read back as one, and a generator and a provider are never both', () {
    final spec = CatalogSpec.parse('store.whisper.catalogs.mine', {'generator': 'whisper_hf', 'source': 'hf://a/b?ref=main', 'include': '*.bin'});
    expect(spec.generator, 'whisper_hf');
    expect(spec.isDocument, isFalse);
    expect(spec.source, 'hf://a/b?ref=main');
    expect(spec.toRaw(), {'generator': 'whisper_hf', 'source': 'hf://a/b?ref=main', 'include': '*.bin'});
    expect(spec, CatalogSpec.parse('x', spec.toRaw()));
    expect(spec, isNot(const CatalogSpec('whisper_hf', {'source': 'hf://a/b?ref=main', 'include': '*.bin'})));
    expect(CatalogSpec.parse('x', 'D:/m.json').isDocument, isTrue);
    expect(() => CatalogSpec.parse('x', {'generator': 'g', 'provider': 'p'}), throwsFormatException);
    expect(() => CatalogSpec.parse('x', {'generator': 3}), throwsFormatException);
  });

  test('a type read out of a repository takes a path, an ssh address and a folder as a git URI', () {
    expect(sourceUri('/srv/repos/o.git', type: 'overlays'), 'git+file:///srv/repos/o.git');
    expect(sourceUri('git@example.org:team/o.git', type: 'overlays'), 'git+ssh://git@example.org/team/o.git');
    expect(sourceUri('https://example.org/team/o.git', type: 'extensions'), 'git+https://example.org/team/o.git');
    expect(sourceUri('git+https://example.org/o.git!/c.toml?ref=main', type: 'overlays'), 'git+https://example.org/o.git!/c.toml?ref=main');
    expect(sourceUri('anthropics/skills', type: 'skills'), 'git+https://github.com/anthropics/skills.git');
    expect(sourceUri('owner/repo/skills/pdf#dev', type: 'skills'), 'git+https://github.com/owner/repo.git!/skills/pdf?ref=dev');
    expect(sourceUri('owner/repo@pdf', type: 'skills'), 'git+https://github.com/owner/repo.git?skill=pdf');
  });

  test('a git URI is read as its repository, folder and ref, and refused when it holds a password or climbs out', () {
    final place = GitUri.parse('git+https://h/o/r.git!/a%20b/c?ref=feature/x');
    expect((place.repo, place.path, place.ref), ('https://h/o/r.git', 'a b/c', 'feature/x'));
    expect(GitUri.parse('git+https://h/o/r.git').ref, isNull);
    for (final bad in ['https://h/r.git', 'git+https://u:p@h/r.git', 'git+https://h/r.git!/../x', 'git+https://h/r.git?ref=-x', 'git+h/r.git']) {
      expect(() => GitUri.parse(bad), throwsFormatException, reason: bad);
    }
    expect(GitUri.fromAos('git@h:o/r.git', 'v1', 'k x'), 'git+ssh://git@h/o/r.git!/k%20x?ref=v1');
    expect(GitUri.fromAos('/srv/r', 'main', ''), 'git+file:///srv/r?ref=main');
  });

  test('a ref is read, set and taken out with every other part of the address kept', () {
    expect(refOf('git+https://h/o/r.git!/c.toml?ref=dev'), 'dev');
    expect(refOf('git+https://h/o/r.git'), isNull);
    expect(isPinnedUri('git+https://h/o/r.git?ref=0f3c9d1a5b7e2c4d6f8091a2b3c4d5e6f7a8b9c0'), isTrue);
    expect(isPinnedUri('git+https://h/o/r.git?ref=main'), isFalse, reason: 'a branch is followed, not fixed');
    expect(withRef('git+https://h/o/r.git!/c.toml?ref=main&x=1', 'abc'), 'git+https://h/o/r.git!/c.toml?x=1&ref=abc');
    expect(withRef('git+https://h/o/r.git!/c.toml?ref=main', null), 'git+https://h/o/r.git!/c.toml');
    expect(withRef('git+https://h/o/r.git', 'v1'), 'git+https://h/o/r.git?ref=v1');
  });
}
