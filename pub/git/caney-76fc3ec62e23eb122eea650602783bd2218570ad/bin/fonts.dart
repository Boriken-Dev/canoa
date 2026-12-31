// Fetches the fonts the web engine falls back to into an app's `web/`, so its build has them and a page asks Google for none.
// The list is that of the engine of the app's own Flutter. Files already there are left; nothing is fetched without --yes.
//
//   dart run caney:fonts [--to web] [--only <name>,...] [--from <address>] [--flutter <root>] [--yes]
import 'dart:io';
import 'dart:isolate';
import 'dart:typed_data';

import '../tool/web/fallback_fonts.dart' show engineFontFiles, webEngine;

const _host = 'https://fonts.gstatic.com/s/';

const _usage =
    '''
Usage: dart run caney:fonts [options]

  --to FOLDER       the app's web folder (default: web); the files go to FOLDER/assets/fonts/fallback/
  --only NAMES      some scripts (arabic, jp, emoji) or languages (ja, zh-HK) of the list, and Roboto
  --from ADDRESS    where the files are fetched from (default: $_host)
  --flutter ROOT    the Flutter whose engine says which files there are (default: the app's)
  --yes             fetch; without it the host is asked only how large each missing file is''';

class _Fault implements Exception {
  _Fault(this.message);

  final String message;
}

class _Request {
  String to = 'web';
  String from = _host;
  String? flutter;
  bool yes = false;
  final only = <String>[];
}

_Request _parse(List<String> arguments) {
  final request = _Request();
  for (var i = 0; i < arguments.length; i++) {
    final argument = arguments[i];
    String value() => i + 1 < arguments.length
        ? arguments[++i]
        : throw _Fault('Missing value after $argument\n$_usage');
    switch (argument) {
      case '--to':
        request.to = value();
      case '--only':
        request.only.addAll(
          value().split(',').map((each) => each.trim()).where((e) => e != ''),
        );
      case '--from':
        final from = value();
        request.from = from.endsWith('/') ? from : '$from/';
      case '--flutter':
        request.flutter = value();
      case '--yes':
        request.yes = true;
      default:
        throw _Fault('Unknown argument $argument\n$_usage');
    }
  }
  return request;
}

Future<Directory> _flutterRoot(String? named) async {
  if (named != null) return Directory(named);
  // As the app resolves it, which is the Flutter its build is made with.
  final library = await Isolate.resolvePackageUri(
    Uri.parse('package:flutter/flutter.dart'),
  );
  if (library == null) {
    throw _Fault('Could not resolve package:flutter: name it with --flutter.');
  }
  return Directory.fromUri(library.resolve('../../..'));
}

/// Each file of the engine's list, with the family it is of: `Noto Sans JP` for all its slices.
Map<String, String> _families(Directory flutter) {
  final files = engineFontFiles(flutter);
  final data = File('${webEngine(flutter).path}/font_fallback_data.dart')
      .readAsStringSync();
  final named = {
    for (final match in RegExp(
      r"NotoFont\(\s*'([^']+?)(?: \d+)?',\s*'([^']+)'",
    ).allMatches(data))
      match[2]!: match[1]!,
  };
  return {
    for (final path in files)
      path: named[path] ?? (path.startsWith('roboto/') ? 'Roboto' : path),
  };
}

String _key(String name) =>
    name.toLowerCase().replaceAll(RegExp('[^a-z0-9]'), '');

/// A family as `--only` names it: `old-turkic` for Noto Sans Old Turkic.
String _shortName(String family) => family
    .replaceFirst(RegExp('^Noto (Sans |Serif )?'), '')
    .toLowerCase()
    .replaceAll(' ', '-');

/// The languages the engine prefers some families for, as it says them itself; none where it does not.
Map<String, List<String>> _languages(Directory flutter) {
  final file = File('${webEngine(flutter).path}/font_fallback_service.dart');
  if (!file.existsSync()) return const {};
  final table = RegExp(r'_kLanguageFontPreferences\b[^{]*\{([^}]*)\}')
      .firstMatch(file.readAsStringSync())?[1];
  return {
    for (final match in RegExp(
      r"'([A-Za-z-]+)':\s*<String>\[([^\]]*)\]",
    ).allMatches(table ?? ''))
      match[1]!: RegExp("'([^']+)'")
          .allMatches(match[2]!)
          .map((each) => each[1]!)
          .toList(),
  };
}

/// The files of [families] that [only] asks for. Roboto goes with any of them: the engine asks for it on every page whose app
/// has none of its own.
List<String> _wanted(
  Map<String, String> families,
  Map<String, List<String>> languages,
  List<String> only,
) {
  if (only.isEmpty) return families.keys.toList();
  final names = <String, Set<String>>{};
  for (final family in families.values.toSet()) {
    for (final name in [
      family,
      _shortName(family),
      if (family == 'Noto Color Emoji') 'emoji',
    ]) {
      (names[_key(name)] ??= {}).add(family);
    }
  }
  final asked = {'Roboto'};
  for (final name in only) {
    final tag = name.replaceAll('_', '-').toLowerCase();
    final preferred = [
      for (final MapEntry(key: language, value: each) in languages.entries)
        if (language.toLowerCase() == tag) ...each,
    ];
    final found = [
      ...?names[_key(name)],
      ...preferred.where(families.containsValue),
    ];
    if (found.isEmpty) {
      final scripts = families.values.toSet().map(_shortName).toList()..sort();
      throw _Fault(
        'The list has no fonts for $name.\n'
        'Scripts: ${scripts.join(', ')}, emoji.\n'
        'Languages: ${languages.keys.join(', ')}.',
      );
    }
    asked.addAll(found);
  }
  return [
    for (final MapEntry(key: path, value: family) in families.entries)
      if (asked.contains(family)) path,
  ];
}

String _size(int bytes) => bytes < 1000000
    ? '${(bytes / 1000).toStringAsFixed(1)} kB'
    : '${(bytes / 1000000).toStringAsFixed(1)} MB';

/// Does [each] for all of [items], eight at a time.
Future<void> _eight<T>(
  Iterable<T> items,
  Future<void> Function(T item) each,
) async {
  final left = items.iterator;
  Future<void> one() async {
    while (left.moveNext()) {
      await each(left.current);
    }
  }

  await Future.wait([for (var i = 0; i < 8; i++) one()]);
}

const _wait = Duration(seconds: 60);

Future<HttpClientResponse> _ask(
  HttpClient client,
  String method,
  Uri address,
) async {
  final request = await client.openUrl(method, address).timeout(_wait);
  // The file's own bytes, so that its length is the one to check.
  request.headers.set(HttpHeaders.acceptEncodingHeader, 'identity');
  final response = await request.close().timeout(_wait);
  if (response.statusCode != 200) {
    await response.drain<void>().timeout(_wait);
    throw HttpException('the host answered ${response.statusCode}');
  }
  return response;
}

/// Why [bytes] are not the whole file at [path], or null. A woff2 says its own length.
String? _notWhole(String path, Uint8List bytes, int length) {
  if (length >= 0 && bytes.length != length) {
    return '${bytes.length} bytes of $length arrived';
  }
  if (!path.endsWith('.woff2')) return null;
  if (bytes.length < 12 || String.fromCharCodes(bytes, 0, 4) != 'wOF2') {
    return 'not a woff2 file';
  }
  final declared = ByteData.sublistView(bytes).getUint32(8);
  return declared == bytes.length
      ? null
      : '${bytes.length} bytes of the $declared it says it has';
}

/// Fetches [address] to [target], which is there whole or not at all.
Future<void> _fetch(
  HttpClient client,
  Uri address,
  File target,
  int length,
) async {
  final response = await _ask(client, 'GET', address);
  final read = BytesBuilder(copy: false);
  await response.timeout(_wait).forEach(read.add);
  final bytes = read.takeBytes();
  final fault = _notWhole(
    address.path,
    bytes,
    length >= 0 ? length : response.contentLength,
  );
  if (fault != null) throw HttpException(fault);
  final part = File('${target.path}.part');
  part.parent.createSync(recursive: true);
  try {
    part.writeAsBytesSync(bytes);
    part.renameSync(target.path);
  } finally {
    if (part.existsSync()) part.deleteSync();
  }
}

String _why(Object error) => switch (error) {
  HttpException(:final message) => message,
  SocketException(:final message) => message,
  FileSystemException(:final message) => message,
  _ => '$error',
};

/// Writes the licence of the fonts of [families] that are in [folder], beside them, for `dart run caney:notices`.
void _writeLicences(Directory folder, Map<String, String> families) {
  final there = {
    for (final MapEntry(key: path, value: family) in families.entries)
      if (File('${folder.path}/$path').existsSync()) family,
  };
  final cjk = RegExp(r'^Noto Sans (HK|JP|KR|SC|TC)$');
  final noto = there.where((family) => family.startsWith('Noto ')).toList();
  void write(String name, List<String> holders) =>
      File('${folder.path}/$name.txt')
          .writeAsStringSync('${holders.join('\n')}\n\n$_ofl');

  if (noto.isNotEmpty) {
    write('Noto fonts', [
      if (noto.any((each) => each != 'Noto Color Emoji' && !cjk.hasMatch(each))) 'Copyright 2022 The Noto Project Authors (https://github.com/notofonts)',
      if (noto.any(cjk.hasMatch)) "Copyright 2014-2021 Adobe (http://www.adobe.com/), with Reserved Font Name 'Source'",
      if (noto.contains('Noto Color Emoji'))
        'Copyright 2021 Google Inc. All Rights Reserved.',
    ]);
  }
  if (there.contains('Roboto')) {
    write('Roboto font', [
      'Copyright 2011 The Roboto Project Authors (https://github.com/googlefonts/roboto-classic)',
    ]);
  }
}

Future<int> runFonts(
  List<String> arguments, {
  Directory? app,
  StringSink? out,
  StringSink? err,
}) async {
  final said = out ?? stdout;
  final faults = err ?? stderr;
  final _Request request;
  final Map<String, String> families;
  final List<String> wanted;
  final String into;
  try {
    request = _parse(arguments);
    final flutter = await _flutterRoot(request.flutter);
    families = _families(flutter);
    wanted = _wanted(families, _languages(flutter), request.only);
  } on _Fault catch (fault) {
    faults.writeln(fault.message);
    return 2;
  } on FileSystemException catch (error) {
    faults.writeln('${error.message}: ${error.path}');
    return 2;
  }
  into = '${request.to}/assets/fonts/fallback/';
  final folder = Directory(
    File(into).isAbsolute ? into : '${(app ?? Directory.current).path}/$into',
  );
  File target(String path) => File('${folder.path}/$path');
  final missing = [
    for (final path in wanted)
      if (!target(path).existsSync()) path,
  ];
  if (missing.isEmpty) {
    if (request.yes) _writeLicences(folder, families);
    said.writeln('All ${wanted.length} font files are in $into.');
    return 0;
  }

  final from = Uri.parse(request.from);
  final client = HttpClient()
    ..autoUncompress = false
    ..connectionTimeout = const Duration(seconds: 30);
  try {
    // The sizes first: nothing is fetched before they are said.
    final sizes = <String, int>{};
    String? silent;
    await _eight(missing, (path) async {
      try {
        final response = await _ask(client, 'HEAD', from.resolve(path));
        await response.drain<void>().timeout(_wait);
        sizes[path] = response.contentLength;
      } on Exception catch (error) {
        silent ??= '$path: ${_why(error)}';
      }
    });
    final known = sizes.values.where((size) => size >= 0);
    final unknown = missing.length - known.length;
    said.writeln(
      '${missing.length} font files to fetch, ${_size(known.fold(0, (a, b) => a + b))}'
      '${unknown == 0 ? '' : ' and $unknown of a size the host did not say'}, from ${request.from}\n'
      'into $into (${wanted.length - missing.length} of ${wanted.length} are there)',
    );
    if (silent != null) faults.writeln('No size for $silent');
    if (!request.yes) {
      said.writeln('Nothing was fetched: run this again with --yes.');
      return 1;
    }
    final failed = <String>[];
    await _eight(missing, (path) async {
      try {
        await _fetch(
          client,
          from.resolve(path),
          target(path),
          sizes[path] ?? -1,
        );
      } on Exception catch (error) {
        failed.add('$path: ${_why(error)}');
      }
    });
    _writeLicences(folder, families);
    said.writeln('Fetched ${missing.length - failed.length} files.');
    if (failed.isEmpty) return 0;
    faults.writeln('Not fetched:');
    (failed..sort()).forEach(faults.writeln);
    return 1;
  } finally {
    client.close(force: true);
  }
}

Future<void> main(List<String> arguments) async {
  exitCode = await runFonts(arguments);
}

// The SIL Open Font License 1.1, under which the Noto fonts and Roboto are given.
const _ofl = '''
This Font Software is licensed under the SIL Open Font License, Version 1.1.
This license is copied below, and is also available with a FAQ at:
https://scripts.sil.org/OFL


-----------------------------------------------------------
SIL OPEN FONT LICENSE Version 1.1 - 26 February 2007
-----------------------------------------------------------

PREAMBLE
The goals of the Open Font License (OFL) are to stimulate worldwide
development of collaborative font projects, to support the font creation
efforts of academic and linguistic communities, and to provide a free and
open framework in which fonts may be shared and improved in partnership
with others.

The OFL allows the licensed fonts to be used, studied, modified and
redistributed freely as long as they are not sold by themselves. The
fonts, including any derivative works, can be bundled, embedded,
redistributed and/or sold with any software provided that any reserved
names are not used by derivative works. The fonts and derivatives,
however, cannot be released under any other type of license. The
requirement for fonts to remain under this license does not apply
to any document created using the fonts or their derivatives.

DEFINITIONS
"Font Software" refers to the set of files released by the Copyright
Holder(s) under this license and clearly marked as such. This may
include source files, build scripts and documentation.

"Reserved Font Name" refers to any names specified as such after the
copyright statement(s).

"Original Version" refers to the collection of Font Software components as
distributed by the Copyright Holder(s).

"Modified Version" refers to any derivative made by adding to, deleting,
or substituting -- in part or in whole -- any of the components of the
Original Version, by changing formats or by porting the Font Software to a
new environment.

"Author" refers to any designer, engineer, programmer, technical
writer or other person who contributed to the Font Software.

PERMISSION & CONDITIONS
Permission is hereby granted, free of charge, to any person obtaining
a copy of the Font Software, to use, study, copy, merge, embed, modify,
redistribute, and sell modified and unmodified copies of the Font
Software, subject to the following conditions:

1) Neither the Font Software nor any of its individual components,
in Original or Modified Versions, may be sold by itself.

2) Original or Modified Versions of the Font Software may be bundled,
redistributed and/or sold with any software, provided that each copy
contains the above copyright notice and this license. These can be
included either as stand-alone text files, human-readable headers or
in the appropriate machine-readable metadata fields within text or
binary files as long as those fields can be easily viewed by the user.

3) No Modified Version of the Font Software may use the Reserved Font
Name(s) unless explicit written permission is granted by the corresponding
Copyright Holder. This restriction only applies to the primary font name as
presented to the users.

4) The name(s) of the Copyright Holder(s) or the Author(s) of the Font
Software shall not be used to promote, endorse or advertise any
Modified Version, except to acknowledge the contribution(s) of the
Copyright Holder(s) and the Author(s) or with their explicit written
permission.

5) The Font Software, modified or unmodified, in part or in whole,
must be distributed entirely under this license, and must not be
distributed under any other license. The requirement for fonts to
remain under this license does not apply to any document created
using the Font Software.

TERMINATION
This license becomes null and void if any of the above conditions are
not met.

DISCLAIMER
THE FONT SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND,
EXPRESS OR IMPLIED, INCLUDING BUT NOT LIMITED TO ANY WARRANTIES OF
MERCHANTABILITY, FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT
OF COPYRIGHT, PATENT, TRADEMARK, OR OTHER RIGHT. IN NO EVENT SHALL THE
COPYRIGHT HOLDER BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER LIABILITY,
INCLUDING ANY GENERAL, SPECIAL, INDIRECT, INCIDENTAL, OR CONSEQUENTIAL
DAMAGES, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING
FROM, OUT OF THE USE OR INABILITY TO USE THE FONT SOFTWARE OR FROM
OTHER DEALINGS IN THE FONT SOFTWARE.
''';
