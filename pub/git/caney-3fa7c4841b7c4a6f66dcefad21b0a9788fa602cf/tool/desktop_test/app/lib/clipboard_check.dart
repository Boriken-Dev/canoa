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
//   secret TEXT MS [LATE]
//                         by `copySecret`, to be cleared after MS: "secret onTime", or "secret not copied". With LATE it takes so long to
//                         fetch, and "secret asked" is said first, once what was on the clipboard at the press has been read
//   clear                 by `clearSecretCopy`: "cleared true"
//   often N COMMAND...    the command N times with GTK's events in between, a write only once the one before it is over, as it would give way
//                         to it: "often R refused of N"
//   gap COMMAND...        Linux: "gap waiting", and then the command once GTK has no window of the app in use, "gap true", looked for at each
//                         turn; after 10 seconds all the same, "gap false". Given before the app is stopped, it is asked for in that moment
//   used N                "used N" as soon as the app may use the clipboard, on Wayland with a window in use; tried for 15 seconds
//   hang MS               the app does nothing for so long, then "hung"
//   quit [MS]             ends, after MS
//
// Values are percent-encoded. A picture is given as its number of bytes, or `real:WIDTH:HEIGHT` for one that can be decoded, files as paths with commas between. `later:MS:VALUE` comes MS
// milliseconds after it is asked for ("fetch KIND" is said then, "gives KIND" as they are there), `later:throw` throws and `later:none` gives nothing.
//
// On macOS CANEY_DESKTOP_PASTEBOARD names the pasteboard, which must not be the general one: without a name the check does not start.
// ignore_for_file: implementation_imports
import 'dart:async';
import 'dart:io';

import 'package:caney/caney.dart';
import 'package:caney/src/files/clipboard_system.dart';
import 'package:caney/src/files/desktop_hub.dart' show desktopFilesOf;
import 'package:caney/src/files/dib_png.dart' show encodePng;
import 'package:caney/src/files/linux_clipboard.dart';
import 'package:caney/src/files/listen_io.dart'
    show wholeClipboard, wholeClipboardForTesting;
import 'package:caney/src/files/macos_clipboard.dart';
import 'package:caney/src/files/macos_plugin.dart';
import 'package:flutter/services.dart';
import 'package:flutter/widgets.dart';

BuildContext get _context => WidgetsBinding.instance.rootElement!;

/// Whether the app may use the clipboard now. Of no kind: nothing is fetched for it.
Future<bool> _mayUse() async =>
    await readClipboard(_context, kinds: const {}) is! ClipboardRefused;

String _names(Iterable<ClipKind> kinds) => kinds.isEmpty
    ? '-'
    : (kinds.map((it) => it.name).toList()..sort()).join(',');

void Function()? _listening;

/// A picture of [length] bytes, which is none but its first: nothing here looks into it.
/// Written in place: made as a list of numbers first, 3 MB held the app up for seconds.
Uint8List checkPicture(int length) {
  final bytes = Uint8List(length)
    ..setAll(0, const [0x89, 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A, 0x0A]);
  for (var at = 8; at < length; at++) {
    bytes[at] = at % 251;
  }
  return bytes;
}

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
    final value = of(rest.join(':'));
    say('gives $kind');
    return value;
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
    case 'secret':
      final answer = await copySecret(_context, () async {
        if (words.length > 3) {
          // Answered after what the copy itself asked before.
          await readClipboard(_context, kinds: const {ClipKind.text});
          say('secret asked');
          await Future<void>.delayed(
            Duration(milliseconds: int.parse(words[3])),
          );
        }
        return Uri.decodeComponent(words[1]);
      }, clearAfter: Duration(milliseconds: int.parse(words[2])));
      say(
        answer is SecretCopied
            ? 'secret ${answer.clearing.name}'
            : 'secret not copied',
      );
    case 'clear':
      say('cleared ${await clearSecretCopy()}');
    case 'often':
      final times = int.parse(words[1]);
      final all = <Future<void>>[];
      var refused = 0;
      for (var at = 0; at < times; at++) {
        final done = clipboardCommand(words.sublist(2), (line) {
          if (line.endsWith(' refused')) refused++;
        });
        all.add(done);
        if (words[2] == 'write') await done;
        await Future<void>.delayed(Duration.zero);
      }
      await Future.wait(all);
      say('often $refused refused of $times');
    case 'gap':
      final gtk = (wholeClipboard.system as LinuxWholeClipboard).gtk;
      say('gap waiting');
      final since = Stopwatch()..start();
      while (gtk.mayUseClipboard && since.elapsed.inSeconds < 10) {
        await Future<void>.delayed(Duration.zero);
      }
      say('gap ${!gtk.mayUseClipboard}');
      await clipboardCommand(words.sublist(1), say);
    case 'used':
      for (var tries = 0; tries < 300; tries++) {
        if (await _mayUse()) return say('used ${words[1]}');
        await Future<void>.delayed(const Duration(milliseconds: 50));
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
