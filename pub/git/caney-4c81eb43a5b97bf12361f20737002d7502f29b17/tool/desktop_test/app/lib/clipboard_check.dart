// The clipboard of every kind, driven from outside by commands. On Linux they come with the others (`check_linux.dart`, run by
// `check_linux.sh --only clipboard`). Elsewhere CANEY_DESKTOP_CLIPBOARD names a folder: `commands.txt` there is read every 50 ms, a command a
// line, and `heard.txt` gets the answers (`check_macos.sh --only clipboard`, `clipboard.ps1`).
//
//   watch | unwatch       "news KINDS [private]" for each change by others, "news own" for the app's own
//   read [private] [most=BYTES]
//                         "read KIND=VALUE... [private] [large=KINDS]", or "read refused", "read private", "read unanswered"
//   write KIND=VALUE... [private] [now]
//                         "wrote KINDS-FETCHED-NOW", or "wrote refused", "wrote unavailable never=KINDS later=KINDS"
//   copy engine|caney TEXT
//                         text by Flutter's own `Clipboard.setData`, or by `copyText`: "copied true"
//   hang MS               the app does nothing for so long, then "hung"
//   quit [MS]             ends, after MS
//
// Values are percent-encoded. A picture is given as its number of bytes, or `real:WIDTH:HEIGHT` for one that can be decoded, files as paths with commas between. `later:MS:VALUE` comes MS
// milliseconds after it is asked for ("fetch KIND" is said then), `later:throw` throws and `later:none` gives nothing.
//
// On macOS CANEY_DESKTOP_PASTEBOARD names the pasteboard, which must not be the general one: without a name the check does not start.
// ignore_for_file: implementation_imports
import 'dart:async';
import 'dart:io';

import 'package:caney/caney.dart';
import 'package:caney/src/files/clipboard_system.dart';
import 'package:caney/src/files/desktop_hub.dart' show desktopFilesOf;
import 'package:caney/src/files/dib_png.dart' show encodePng;
import 'package:caney/src/files/listen_io.dart' show wholeClipboardForTesting;
import 'package:caney/src/files/macos_clipboard.dart';
import 'package:caney/src/files/macos_plugin.dart';
import 'package:flutter/services.dart';
import 'package:flutter/widgets.dart';

BuildContext get _context => WidgetsBinding.instance.rootElement!;

String _names(Iterable<ClipKind> kinds) => kinds.isEmpty
    ? '-'
    : (kinds.map((it) => it.name).toList()..sort()).join(',');

void Function()? _listening;

/// A picture of [length] bytes, which is none but its first: nothing here looks into it.
Uint8List checkPicture(int length) => Uint8List.fromList([
  for (var at = 0; at < length; at++)
    at < 8
        ? const [0x89, 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A, 0x0A][at]
        : at % 251,
]);

Uint8List _picture(String given) {
  final parts = given.split(':');
  if (parts.length < 3) return checkPicture(int.parse(given));
  final width = int.parse(parts[1]), height = int.parse(parts[2]);
  final rgba = Uint8List(width * height * 4)
    ..fillRange(0, width * height * 4, 255);
  return encodePng(width, height, rgba);
}

ClipValue<T> _value<T extends Object>(
  String kind,
  String given,
  T Function(String text) of,
  void Function(String line) say,
) {
  if (!given.startsWith('later:')) return ClipValue(of(given));
  final [_, how, ...rest] = given.split(':');
  return ClipValue.later(() async {
    say('fetch $kind');
    if (how == 'throw') throw StateError('the check throws');
    if (how == 'none') return null;
    await Future<void>.delayed(Duration(milliseconds: int.parse(how)));
    return of(rest.join(':'));
  });
}

/// Does what [words] ask and gives the answer to [say].
Future<void> clipboardCommand(
  List<String> words,
  void Function(String line) say,
) async {
  final given = {
    for (final word in words.skip(1))
      if (word.indexOf('=') case final at when at > 0)
        word.substring(0, at): word.substring(at + 1),
  };
  switch (words.first) {
    case 'watch':
      void hear() => say(switch (clipboardWatch.value) {
        final news? =>
          'news ${switch (news.kinds) {
            final it? => _names(it),
            null => 'unknown',
          }}${news.isPrivate == true ? ' private' : ''}',
        null => 'news own',
      });
      _listening = hear;
      clipboardWatch.addListener(hear);
      say('watching ${clipboardWatch.available}');
    case 'unwatch':
      if (_listening case final hear?) clipboardWatch.removeListener(hear);
      _listening = null;
      say('unwatched');
    case 'read':
      final answer = await readClipboard(
        _context,
        alsoPrivate: words.contains('private'),
        maxBytes: int.parse(given['most'] ?? '${64 << 20}'),
        timeout: const Duration(seconds: 15),
      );
      say(switch (answer) {
        ClipboardRead(:final contents, :final tooLarge) => [
          'read',
          if (contents.text case final it?) 'text=${Uri.encodeComponent(it)}',
          if (contents.html case final it?) 'html=${Uri.encodeComponent(it)}',
          if (contents.picture case final it?) 'picture=${it.length}',
          if (contents.files.isNotEmpty)
            'files=${contents.files.map((it) => it.path).join(',')}',
          if (contents.isPrivate == true) 'private',
          if (tooLarge.isNotEmpty) 'large=${_names(tooLarge)}',
        ].join(' '),
        ClipboardRefused() => 'read refused',
        ClipboardIsPrivate() => 'read private',
        ClipboardUnanswered() => 'read unanswered',
      });
    case 'copy':
      final text = Uri.decodeComponent(words[2]);
      if (words[1] == 'engine') {
        await Clipboard.setData(ClipboardData(text: text));
        say('copied true');
      } else {
        say('copied ${await copyText(_context, text)}');
      }
    case 'write':
      ClipValue<T>? of<T extends Object>(
        String kind,
        T Function(String) make,
      ) => switch (given[kind]) {
        final it? => _value(kind, it, make, say),
        null => null,
      };
      final answer = await writeClipboard(
        _context,
        ClipboardOffer(
          text: of('text', Uri.decodeComponent),
          html: of('html', Uri.decodeComponent),
          picture: of('picture', _picture),
          files: of('files', (it) => it.split(',')),
          isPrivate: words.contains('private'),
        ),
        fetchNow: words.contains('now'),
      );
      say(switch (answer) {
        ClipboardWritten(:final fetchedNow) => 'wrote ${_names(fetchedNow)}',
        ClipboardWriteRefused() => 'wrote refused',
        ClipboardWriteUnavailable(:final kinds, :final later) =>
          'wrote unavailable never=${_names(kinds)} later=${_names(later)}',
      });
  }
}

void runClipboardCheck(String folder) {
  final heard = File('$folder/heard.txt');
  void say(String line) =>
      heard.writeAsStringSync('$line\n', mode: FileMode.append);
  if (Platform.isMacOS) {
    final name = Platform.environment['CANEY_DESKTOP_PASTEBOARD'] ?? '';
    if (!name.startsWith('caney.check.')) {
      say('no pasteboard of its own');
      exit(3);
    }
    wholeClipboardForTesting = WholeClipboard(
      MacClipboard(MacPluginCalls(pasteboard: name)),
      filesOf: desktopFilesOf,
    );
  }
  WindowsHost.run(
    const ColoredBox(color: Color(0xFF204060)),
    mainWindow: const MainWindow(
      size: Size(500, 300),
      title: 'caney clipboard',
    ),
  );
  var done = 0;
  WidgetsBinding.instance.addPostFrameCallback((_) {
    say('ready');
    Timer.periodic(const Duration(milliseconds: 50), (_) {
      final commands = File('$folder/commands.txt');
      if (!commands.existsSync()) return;
      // The last line may be half written.
      final lines = commands.readAsStringSync().split('\n')..removeLast();
      while (done < lines.length) {
        final words = lines[done++].trim().split(' ');
        final time = Duration(
          milliseconds: words.length > 1 ? int.tryParse(words[1]) ?? 0 : 0,
        );
        switch (words.first) {
          case 'quit':
            Timer(time, () => exit(0));
            continue;
          case 'hang':
            sleep(time);
            say('hung');
            continue;
        }
        unawaited(clipboardCommand(words, say));
      }
    });
  });
}
