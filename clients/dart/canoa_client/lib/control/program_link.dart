/// A `canoa link` process: the host's frames with a length in front, and a [HostLink] for each stream.
///
/// Only this library uses `dart:io`. The multiplexer is the `cabuya` package; what is added here is the length that
/// `link` writes in front of each of its frames, and the words for the program ending.
library;

import 'dart:async';
import 'dart:convert';
import 'dart:io';
import 'dart:typed_data';

import 'package:cabuya/cabuya.dart';
import 'package:caney_core/caney_core.dart' show AppWords;

import '../brand.dart';
import '../l10n/base_text.dart';
import 'host_link.dart';

/// The most bytes one frame may carry, which is what `link` accepts.
const int linkFrameLimit = 64 * 1024 + 1024;

/// The program ended, or one stream of it did. [message] is a sentence.
final class ProgramEnded extends StateError {
  ProgramEnded(String words, {this.exitCode, this.reason}) : super(words);

  /// The program's status, when it has exited.
  final int? exitCode;

  /// The stream's reason (`refused`, `revoked`, `done`, `link-lost`, `protocol`), when a stream ended.
  final String? reason;

  @override
  String toString() => message;
}

/// The sentence for a program that exited with [code], or for a stream the host ended with [reason].
///
/// A program that exited with a status other than 0 and wrote a line of its own is quoted: that line is what it said.
/// Anything else is one of this package's sentences, in [language].
String linkWords(
  String language, {
  int? code,
  String? reason,
  String? text,
  String stderr = '',
}) {
  final words = AppWords(language, app: canoaWords, brand: canoaBrand);
  if (code != null && code != 0) {
    final line = _lastLine(stderr);
    if (line.isNotEmpty) return line;
  }
  if (reason != null) {
    final said = (text ?? '').toLowerCase();
    final key = switch (reason) {
      'refused' => 'link.refused',
      'revoked' when said.contains('stop') => 'link.stopping',
      'revoked' => 'link.revoked',
      'link-lost' => 'link.lost',
      'protocol' => 'link.protocol',
      'done' => 'link.closed',
      _ => 'link.ended',
    };
    return words(key);
  }
  return switch (code) {
    0 => words('link.ended'),
    1 => words('link.host_ended'),
    2 => words('link.config'),
    3 => words('link.held'),
    null => words('link.lost'),
    _ => words('link.program_ended', {'code': code}),
  };
}

String _localeLanguage() {
  final name = Platform.localeName.toLowerCase();
  return name.startsWith('es') ? 'es' : 'en';
}

String _lastLine(String stderr) {
  String? last;
  for (final raw in stderr.split(RegExp(r'\r?\n'))) {
    final line = raw.replaceAll(RegExp(r'[\u0000-\u001f\u007f]'), ' ').replaceAll(RegExp(r'\s+'), ' ').trim();
    if (line.isNotEmpty) last = line;
  }
  if (last == null) return '';
  return last.length <= 400 ? last : last.substring(0, 400);
}

/// One `link` process. [open] is one stream, and [close] ends the process by closing its input. The host goes on.
final class ProgramLink {
  ProgramLink._(this._process, this._mux, this._ended, this._language, this._settle);

  final Process _process;
  final Mux _mux;
  final Completer<String> _ended;
  final String _language;

  /// Waits until the last frame handed to the program has been accepted. Closing the input during a flush does not close it.
  final Future<void> Function() _settle;
  final _streams = <_StreamLink>{};
  final _opening = <String>{};
  var _closed = false;

  /// Completes with the sentence once the program has exited.
  Future<String> get ended => _ended.future;

  /// The program's status, once it has exited.
  int? get exitCode => _exit;

  int? _exit;

  /// Starts [program] with [arguments]. The usual arguments are `link`.
  ///
  /// [environment], when set, is the child's whole environment if [includeParentEnvironment] is false, which a test uses
  /// so the person's home is never read. [language] is `en` or `es`; omitted, it follows this program's locale.
  static Future<ProgramLink> start(
    String program, {
    List<String> arguments = const ['link'],
    String? workingDirectory,
    Map<String, String>? environment,
    bool includeParentEnvironment = true,
    String? language,
  }) async {
    final spoken = language ?? _localeLanguage();
    final Process process;
    try {
      process = await Process.start(
        program,
        arguments,
        workingDirectory: workingDirectory,
        environment: environment,
        includeParentEnvironment: environment == null || includeParentEnvironment,
      );
    } on ProcessException {
      throw ProgramEnded(AppWords(spoken, app: canoaWords, brand: canoaBrand)('link.not_started', {'program': program}));
    }
    final stderr = StringBuffer();
    process.stderr.transform(const Utf8Decoder(allowMalformed: true)).listen((chunk) {
      stderr.write(chunk);
      if (stderr.length > 8000) {
        final kept = stderr.toString();
        stderr
          ..clear()
          ..write(kept.substring(kept.length - 4000));
      }
    });
    final frames = StreamController<Uint8List>();
    final reader = _FrameReader(frames, spoken);
    final ended = Completer<String>();
    late final ProgramLink link;
    // The status is known before the frames stop, so a stream that ends with them can say why.
    final finished = process.exitCode.then((code) {
      link._exit = code;
      final words = linkWords(spoken, code: code, stderr: stderr.toString());
      link._tell(words, code);
      if (!ended.isCompleted) ended.complete(words);
      return words;
    });
    process.stdout.listen(
      reader.add,
      onError: (Object _) {
        if (!frames.isClosed) frames.addError(ProgramEnded(linkWords(spoken, reason: 'link-lost'), reason: 'link-lost'));
      },
      onDone: () async {
        await finished;
        if (!frames.isClosed) await frames.close();
      },
    );
    var writing = Future<void>.value();
    Future<void> send(Uint8List frame) {
      if (frame.length > linkFrameLimit) {
        return Future<void>.error(ProgramEnded(linkWords(spoken, reason: 'protocol'), reason: 'protocol'));
      }
      final bytes = Uint8List(4 + frame.length);
      ByteData.sublistView(bytes).setUint32(0, frame.length, Endian.little);
      bytes.setRange(4, bytes.length, frame);
      final next = writing.then((_) async {
        process.stdin.add(bytes);
        await process.stdin.flush();
      });
      writing = next.catchError((Object _) {});
      return next;
    }

    Future<void> settle() async {
      for (;;) {
        final pending = writing;
        try {
          await pending;
        } on Object {
          // A frame that could not be written still leaves the input to be closed.
        }
        if (identical(writing, pending)) return;
      }
    }

    final mux = Mux(incoming: frames.stream, send: send, side: Side.dialed);
    link = ProgramLink._(process, mux, ended, spoken, settle);
    return link;
  }

  void _tell(String words, int code) {
    for (final stream in _streams) {
      stream._programEnded(words, code);
    }
  }

  /// One stream whose protocol is [name]: `@control`, `@tools`, or an entry's name.
  ///
  /// Each agent conversation can have its own stream with [another] set.
  /// Closing a stream ends that link. The program stays.
  Future<HostLink> open(String name, {bool another = false}) async {
    if (_closed || _ended.isCompleted) {
      throw ProgramEnded(_ended.isCompleted ? await _ended.future : linkWords(_language, reason: 'done'));
    }
    if (!another && (_opening.contains(name) || _streams.any((stream) => stream.name == name))) {
      throw StateError('this link is already open');
    }
    if (!another) _opening.add(name);
    final MuxStream stream;
    try {
      stream = await _mux.open(name);
    } on StreamEnded catch (error) {
      throw ProgramEnded(linkWords(_language, reason: error.reason, text: error.text), reason: error.reason);
    } finally {
      if (!another) _opening.remove(name);
    }
    final link = _StreamLink(name, stream, _language, _streams.remove);
    _streams.add(link);
    return link;
  }

  /// Closes the program's input, which ends the command. The host goes on.
  Future<void> close() async {
    if (_closed) {
      await _ended.future;
      return;
    }
    _closed = true;
    // A flush still in progress makes close() throw and leave the pipe open, so the program never sees the end.
    for (var attempt = 0; attempt < 8; attempt++) {
      await _settle();
      try {
        await _process.stdin.close();
        break;
      } on StateError {
        continue;
      } on Object {
        break;
      }
    }
    await _ended.future;
    await _mux.close();
  }
}

/// Splits a byte stream on a little-endian `u32` length. A length of 0 or past [linkFrameLimit] ends the frames.
final class _FrameReader {
  _FrameReader(this._out, this._language);

  final StreamController<Uint8List> _out;
  final String _language;
  final _buffer = <int>[];
  int? _length;
  var _failed = false;

  void add(List<int> chunk) {
    if (_failed || _out.isClosed) return;
    _buffer.addAll(chunk);
    while (!_failed && !_out.isClosed) {
      if (_length == null) {
        if (_buffer.length < 4) return;
        final head = Uint8List.fromList(_buffer.sublist(0, 4));
        final length = ByteData.sublistView(head).getUint32(0, Endian.little);
        _buffer.removeRange(0, 4);
        if (length == 0 || length > linkFrameLimit) {
          _failed = true;
          _out.addError(ProgramEnded(linkWords(_language, reason: 'protocol'), reason: 'protocol'));
          _buffer.clear();
          return;
        }
        _length = length;
      }
      final length = _length!;
      if (_buffer.length < length) return;
      _out.add(Uint8List.fromList(_buffer.sublist(0, length)));
      _buffer.removeRange(0, length);
      _length = null;
    }
  }
}

final class _StreamLink implements HostLink {
  _StreamLink(this.name, this._stream, this._language, this._forget) {
    unawaited(_pump());
  }

  final String name;
  final MuxStream _stream;
  final String _language;
  final void Function(_StreamLink) _forget;
  final _messages = StreamController<String>();
  var _closed = false;
  String? _words;
  int? _code;

  @override
  Stream<String> get messages => _messages.stream;

  void _programEnded(String words, int code) {
    _words = words;
    _code = code;
  }

  ProgramEnded _explain(StreamEnded error) {
    final words = _words;
    if (words != null && error.reason != 'refused') {
      return ProgramEnded(words, exitCode: _code, reason: error.reason);
    }
    return ProgramEnded(
      linkWords(_language, reason: error.reason, text: error.text),
      exitCode: _code,
      reason: error.reason,
    );
  }

  Future<void> _pump() async {
    try {
      while (!_closed) {
        final bytes = await _stream.receive();
        if (bytes == null || _messages.isClosed) break;
        _messages.add(utf8.decode(bytes, allowMalformed: true));
      }
    } on StreamEnded catch (error) {
      if (!_messages.isClosed) _messages.addError(_explain(error));
    } finally {
      if (!_messages.isClosed) await _messages.close();
    }
  }

  @override
  Future<void> send(String message) async {
    if (_closed) throw ProgramEnded(_words ?? linkWords(_language, reason: 'done'), exitCode: _code, reason: 'done');
    try {
      await _stream.send(utf8.encode(message));
    } on StreamEnded catch (error) {
      throw _explain(error);
    }
  }

  @override
  Future<void> close() async {
    if (_closed) return;
    _closed = true;
    _forget(this);
    _stream.close();
    if (!_messages.isClosed) await _messages.close();
  }
}
