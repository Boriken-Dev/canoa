// The C ABI of crates/canoa-ffi, and nothing above it: one job is one `canoa` command running in this process.
import 'dart:convert';
import 'dart:ffi';
import 'dart:io';
import 'dart:isolate';
import 'dart:typed_data';

import 'package:ffi/ffi.dart';

/// The ABI this code was written for; a library of another is refused.
const int canoaAbiVersion = 5;

// One table with crates/canoa-ffi/src/exports.rs; app/test/host_library_test.dart compares them.
const int statusOk = 0;
const int statusBadArgument = 1;
const int statusUnknownJob = 2;
const int statusFailed = 3;
const int statusPanic = 4;
const int statusUnknownLink = 5;
const int statusNoEntry = 6;
const int statusBusy = 7;
const int statusEnded = 8;
const int statusUnknownPeer = 9;
const int statusRefused = 10;

/// A call the library refused.
final class CanoaNativeError implements Exception {
  const CanoaNativeError(this.call, this.status);
  final String call;
  final int status;
  @override
  String toString() => 'the host library refused $call: status $status';
}

/// What a job has said since it was last read.
final class JobSaid {
  const JobSaid(this.out, this.err, this.dropped, this.exit);
  final List<String> out, err;

  /// How many lines nobody read in time.
  final int dropped;

  /// Its status, once it has ended and given up everything it held.
  final int? exit;
}

/// What the host has sent on a link since it was last read.
final class LinkSaid {
  const LinkSaid(this.messages, this.closed);

  /// Whole ACP messages, in order.
  final List<String> messages;

  /// Nothing more will come.
  final bool closed;
}

/// The library, loaded.
final class CanoaNative implements Finalizable {
  CanoaNative._(DynamicLibrary library, this.path)
    : _start = library.lookupFunction<
        Int32 Function(Pointer<Uint8>, Size, Pointer<Uint64>),
        int Function(Pointer<Uint8>, int, Pointer<Uint64>)
      >('canoa_ffi_job_start'),
      _read = library.lookupFunction<
        Int32 Function(Uint64, Pointer<Pointer<Uint8>>, Pointer<Size>),
        int Function(int, Pointer<Pointer<Uint8>>, Pointer<Size>)
      >('canoa_ffi_job_read'),
      _textFree = library.lookupFunction<Void Function(Pointer<Uint8>, Size), void Function(Pointer<Uint8>, int)>(
        'canoa_ffi_text_free',
      ),
      _stop = library.lookupFunction<Int32 Function(Uint64), int Function(int)>('canoa_ffi_job_stop'),
      _free = library.lookupFunction<Int32 Function(Uint64), int Function(int)>('canoa_ffi_job_free'),
      _linkOpen = library.lookupFunction<
        Int32 Function(Uint64, Pointer<Uint8>, Size, Int64, Pointer<Uint64>),
        int Function(int, Pointer<Uint8>, int, int, Pointer<Uint64>)
      >('canoa_ffi_link_open'),
      _linkSecret = library.lookupFunction<
        Int32 Function(Uint64, Pointer<Uint8>, Size),
        int Function(int, Pointer<Uint8>, int)
      >('canoa_ffi_link_secret'),
      _linkSend = library.lookupFunction<
        Int32 Function(Uint64, Pointer<Uint8>, Size),
        int Function(int, Pointer<Uint8>, int)
      >('canoa_ffi_link_send'),
      _linkRead = library.lookupFunction<
        Int32 Function(Uint64, Pointer<Pointer<Uint8>>, Pointer<Size>),
        int Function(int, Pointer<Pointer<Uint8>>, Pointer<Size>)
      >('canoa_ffi_link_read'),
      _linkClose = library.lookupFunction<Int32 Function(Uint64), int Function(int)>('canoa_ffi_link_close'),
      // Last, so that nothing after it can fail: the library's count of Dart's tables is given up only by this finalizer.
      _library = library,
      _armed = _arm(library) {
    // Straight after, with nothing between that can throw.
    _armed?.attach(this, nullptr);
  }

  /// Hands the library Dart's native API table, and answers the finalizer that gives it up again; null when the library
  /// refuses it. Dart allows no post to a port once its machine is torn down, which comes after the isolate group's end,
  /// when native finalizers are guaranteed to have run. The library then waits for any post in flight and makes none.
  static NativeFinalizer? _arm(DynamicLibrary library) {
    // Looked up before the table is given, so that a missing symbol leaves nothing to give up.
    final finalizer = NativeFinalizer(
      library.lookup<NativeFunction<Void Function(Pointer<Void>)>>('canoa_ffi_dart_forget'),
    );
    final status = library.lookupFunction<Int32 Function(Pointer<Void>), int Function(Pointer<Void>)>(
      'canoa_ffi_dart_api',
    )(NativeApi.initializeApiDLData);
    if (status != statusOk) return null;
    _finalizers.add(finalizer);
    return finalizer;
  }

  // Held for the life of the process: a finalizer that is collected does not run.
  static final List<NativeFinalizer> _finalizers = [];

  final DynamicLibrary _library;

  /// Where it was loaded from.
  final String path;

  /// Whether a link can be given a port to be told on; when not, a link is polled.
  bool get canNotify => _armed != null;
  final NativeFinalizer? _armed;
  final int Function(Pointer<Uint8>, int, Pointer<Uint64>) _start;
  final int Function(int, Pointer<Pointer<Uint8>>, Pointer<Size>) _read;
  final void Function(Pointer<Uint8>, int) _textFree;
  final int Function(int) _stop;
  final int Function(int) _free;
  final int Function(int, Pointer<Uint8>, int, int, Pointer<Uint64>) _linkOpen;
  final int Function(int, Pointer<Uint8>, int) _linkSecret;
  final int Function(int, Pointer<Uint8>, int) _linkSend;
  final int Function(int, Pointer<Pointer<Uint8>>, Pointer<Size>) _linkRead;
  final int Function(int) _linkClose;

  /// Where the built application carries it: beside the executable on Windows, in its `lib` directory on Linux, in its
  /// framework on macOS. Named in full, so that no other directory is searched.
  static String beside(String executable) {
    final directory = File(executable).parent.path;
    if (Platform.isWindows) return '$directory\\canoa_ffi.dll';
    if (Platform.isMacOS) return '${File(directory).parent.path}/Frameworks/canoa_native.framework/canoa_native';
    return '$directory/lib/libcanoa_ffi.so';
  }

  /// Loads the library at [path], else the one the running application carries.
  ///
  /// Throws [ArgumentError] when it cannot be loaded, and [StateError] for a library of another ABI.
  factory CanoaNative.open({String? path}) {
    final where = path ?? beside(Platform.resolvedExecutable);
    final library = DynamicLibrary.open(where);
    // Before any other symbol is looked up: a library of another ABI may lack them, and should be told so.
    final found = library.lookupFunction<Uint32 Function(), int Function()>('canoa_ffi_abi')();
    if (found != canoaAbiVersion) {
      throw StateError('the host library at $where has ABI $found, and this app needs $canoaAbiVersion');
    }
    return CanoaNative._(library, where);
  }

  /// Starts the command [request] names, and answers its job number.
  int start(Map<String, Object?> request) {
    final bytes = utf8.encode(jsonEncode(request));
    final text = malloc<Uint8>(bytes.isEmpty ? 1 : bytes.length);
    final job = malloc<Uint64>();
    try {
      text.asTypedList(bytes.length).setAll(0, bytes);
      final status = _start(text, bytes.length, job);
      if (status != statusOk) throw CanoaNativeError('start', status);
      return job.value;
    } finally {
      malloc.free(text);
      malloc.free(job);
    }
  }

  /// What job [job] has said since the last read.
  JobSaid read(int job) {
    final text = malloc<Pointer<Uint8>>();
    final length = malloc<Size>();
    try {
      final status = _read(job, text, length);
      if (status != statusOk) throw CanoaNativeError('read', status);
      final Object? value;
      try {
        value = jsonDecode(utf8.decode(text.value.asTypedList(length.value)));
      } finally {
        _textFree(text.value, length.value);
      }
      final said = value! as Map<String, Object?>;
      return JobSaid(
        (said['out']! as List<Object?>).cast<String>(),
        (said['err']! as List<Object?>).cast<String>(),
        said['dropped']! as int,
        said['exit'] as int?,
      );
    } finally {
      malloc.free(text);
      malloc.free(length);
    }
  }

  /// Closes job [job]'s input, and returns at once.
  void stop(int job) {
    final status = _stop(job);
    if (status != statusOk) throw CanoaNativeError('stop', status);
  }

  /// Forgets job [job], closing its input if it has not ended.
  void free(int job) {
    final status = _free(job);
    if (status != statusOk) throw CanoaNativeError('free', status);
  }

  /// Opens a link to the entry [entry] of the `serve` job [job] runs: a connection inside this process, needing no proof.
  /// Throws [CanoaNativeError] with [statusNoEntry] when the job serves no such entry (yet), or has stopped.
  ///
  /// With a [notifyPort], the library posts the link's number to it each time the link has something to read and when it ends,
  /// so [readLink] need not be polled; only when [canNotify].
  int openLink(int job, String entry, {SendPort? notifyPort}) {
    if (notifyPort != null && !canNotify) throw ArgumentError('the library cannot notify a port');
    final bytes = utf8.encode(entry);
    final text = malloc<Uint8>(bytes.isEmpty ? 1 : bytes.length);
    final link = malloc<Uint64>();
    try {
      text.asTypedList(bytes.length).setAll(0, bytes);
      final status = _linkOpen(job, text, bytes.length, notifyPort?.nativePort ?? 0, link);
      if (status != statusOk) throw CanoaNativeError('link_open', status);
      return link.value;
    } finally {
      malloc.free(text);
      malloc.free(link);
    }
  }

  /// The 32-byte secret the host of job [job] shares with this process for its links' secret prompts. Throws [CanoaNativeError] with
  /// [statusNoEntry] when the job serves nothing yet or its host has none. Keep it in memory only.
  Uint8List linkSecret(int job) {
    final out = malloc<Uint8>(32);
    try {
      final status = _linkSecret(job, out, 32);
      if (status != statusOk) throw CanoaNativeError('link_secret', status);
      return Uint8List.fromList(out.asTypedList(32));
    } finally {
      out.asTypedList(32).fillRange(0, 32, 0);
      malloc.free(out);
    }
  }

  /// Queues one ACP message for the host. Returns [statusOk], [statusBusy] (send again later) or [statusEnded]; any other
  /// refusal throws.
  int sendOnLink(int link, String message) {
    final bytes = utf8.encode(message);
    final text = malloc<Uint8>(bytes.isEmpty ? 1 : bytes.length);
    try {
      text.asTypedList(bytes.length).setAll(0, bytes);
      final status = _linkSend(link, text, bytes.length);
      if (status != statusOk && status != statusBusy && status != statusEnded) throw CanoaNativeError('link_send', status);
      return status;
    } finally {
      malloc.free(text);
    }
  }

  /// What the host has sent on [link] since the last read.
  LinkSaid readLink(int link) {
    final text = malloc<Pointer<Uint8>>();
    final length = malloc<Size>();
    try {
      final status = _linkRead(link, text, length);
      if (status != statusOk) throw CanoaNativeError('link_read', status);
      final Object? value;
      try {
        value = jsonDecode(utf8.decode(text.value.asTypedList(length.value)));
      } finally {
        _textFree(text.value, length.value);
      }
      final said = value! as Map<String, Object?>;
      return LinkSaid((said['messages']! as List<Object?>).cast<String>(), said['closed']! as bool);
    } finally {
      malloc.free(text);
      malloc.free(length);
    }
  }

  /// Ends [link], and with it the entry's agent for it, and forgets it.
  void closeLink(int link) {
    final status = _linkClose(link);
    if (status != statusOk) throw CanoaNativeError('link_close', status);
  }

  // The peer key: a state machine over byte buffers, the application moving every byte itself. Handles are numbers of one space.

  // Looked up on first use, so that a library without the peer exports fails only where they are asked for.
  late final int Function(Pointer<Uint8>, int, Pointer<Uint64>) _peerKey = _library
      .lookupFunction<Int32 Function(Pointer<Uint8>, Size, Pointer<Uint64>), int Function(Pointer<Uint8>, int, Pointer<Uint64>)>(
        'canoa_ffi_peer_key',
      );
  late final int Function(int, Pointer<Pointer<Uint8>>, Pointer<Size>) _peerId = _textCall('canoa_ffi_peer_id');
  late final int Function(int, Pointer<Uint8>, int) _peerSpki = _library
      .lookupFunction<Int32 Function(Uint64, Pointer<Uint8>, Size), int Function(int, Pointer<Uint8>, int)>('canoa_ffi_peer_spki');
  late final int Function(int, Pointer<Uint8>, int, Pointer<Uint64>) _peerProve = _runCall('canoa_ffi_peer_prove');
  late final int Function(int, Pointer<Uint8>, int, Pointer<Uint64>) _peerPair = _runCall('canoa_ffi_peer_pair');
  late final int Function(int, Pointer<Uint8>, int) _peerStep = _library
      .lookupFunction<Int32 Function(Uint64, Pointer<Uint8>, Size), int Function(int, Pointer<Uint8>, int)>('canoa_ffi_peer_step');
  late final int Function(int, Pointer<Pointer<Uint8>>, Pointer<Size>) _peerTake = _textCall('canoa_ffi_peer_take');
  late final int Function(int, Pointer<Pointer<Uint8>>, Pointer<Size>) _peerProved = _textCall('canoa_ffi_peer_proved');
  late final int Function(int, Pointer<Pointer<Uint8>>, Pointer<Size>) _peerFailure = _textCall('canoa_ffi_peer_failure');
  late final int Function(int, Pointer<Uint64>, Pointer<Uint8>, int) _peerSession = _library
      .lookupFunction<
        Int32 Function(Uint64, Pointer<Uint64>, Pointer<Uint8>, Size),
        int Function(int, Pointer<Uint64>, Pointer<Uint8>, int)
      >('canoa_ffi_peer_session');
  late final int Function(int, Pointer<Uint8>, int, Pointer<Pointer<Uint8>>, Pointer<Size>) _peerSeal = _bytesCall('canoa_ffi_peer_seal');
  late final int Function(int, Pointer<Uint8>, int, Pointer<Pointer<Uint8>>, Pointer<Size>) _peerOpen = _bytesCall('canoa_ffi_peer_open');
  late final int Function(int, Pointer<Pointer<Uint8>>, Pointer<Size>) _peerClose = _textCall('canoa_ffi_peer_close');
  late final int Function(int, Pointer<Uint8>, int, Pointer<Uint8>, int) _peerAgree = _library
      .lookupFunction<
        Int32 Function(Uint64, Pointer<Uint8>, Size, Pointer<Uint8>, Size),
        int Function(int, Pointer<Uint8>, int, Pointer<Uint8>, int)
      >('canoa_ffi_peer_agree');
  late final int Function(int) _peerFree = _library.lookupFunction<Int32 Function(Uint64), int Function(int)>('canoa_ffi_peer_free');

  int Function(int, Pointer<Pointer<Uint8>>, Pointer<Size>) _textCall(String name) => _library
      .lookupFunction<Int32 Function(Uint64, Pointer<Pointer<Uint8>>, Pointer<Size>), int Function(int, Pointer<Pointer<Uint8>>, Pointer<Size>)>(
        name,
      );
  int Function(int, Pointer<Uint8>, int, Pointer<Uint64>) _runCall(String name) => _library
      .lookupFunction<Int32 Function(Uint64, Pointer<Uint8>, Size, Pointer<Uint64>), int Function(int, Pointer<Uint8>, int, Pointer<Uint64>)>(
        name,
      );
  int Function(int, Pointer<Uint8>, int, Pointer<Pointer<Uint8>>, Pointer<Size>) _bytesCall(String name) => _library
      .lookupFunction<
        Int32 Function(Uint64, Pointer<Uint8>, Size, Pointer<Pointer<Uint8>>, Pointer<Size>),
        int Function(int, Pointer<Uint8>, int, Pointer<Pointer<Uint8>>, Pointer<Size>)
      >(name);

  /// Runs [call] with [bytes] copied to native memory; null is a null pointer and 0, an empty list a valid pointer and 0.
  static T _withBytes<T>(Uint8List? bytes, T Function(Pointer<Uint8> pointer, int length) call) {
    if (bytes == null) return call(nullptr, 0);
    final pointer = malloc<Uint8>(bytes.isEmpty ? 1 : bytes.length);
    try {
      pointer.asTypedList(bytes.length).setAll(0, bytes);
      return call(pointer, bytes.length);
    } finally {
      malloc.free(pointer);
    }
  }

  /// What [call] gave through its pointer and length, copied out and freed; null when it gave none. [also] are statuses that are
  /// answers and not refusals, returned as they are with no bytes.
  ({int status, Uint8List? bytes}) _gives(String name, int Function(Pointer<Pointer<Uint8>>, Pointer<Size>) call, {Set<int> also = const {}}) {
    final text = malloc<Pointer<Uint8>>();
    final length = malloc<Size>();
    try {
      final status = call(text, length);
      if (status != statusOk) {
        if (also.contains(status)) return (status: status, bytes: null);
        throw CanoaNativeError(name, status);
      }
      if (text.value == nullptr) return (status: status, bytes: null);
      try {
        return (status: status, bytes: Uint8List.fromList(text.value.asTypedList(length.value)));
      } finally {
        _textFree(text.value, length.value);
      }
    } finally {
      malloc.free(text);
      malloc.free(length);
    }
  }

  /// Opens the key of the home at [home] (this user's home when null), making its `identity-noise` if it has none, and answers
  /// its handle. Nothing else is written there. Throws [CanoaNativeError] with [statusFailed] when the key cannot be read or made,
  /// and [statusBusy] at 16 keys.
  int peerKey({String? home}) {
    final out = malloc<Uint64>();
    try {
      final status = home == null
          ? _peerKey(nullptr, 0, out)
          : _withBytes(Uint8List.fromList(utf8.encode(home)), (pointer, length) => _peerKey(pointer, length, out));
      if (status != statusOk) throw CanoaNativeError('peer_key', status);
      return out.value;
    } finally {
      malloc.free(out);
    }
  }

  /// The key's peer id, `sha256:` and 64 hex digits.
  String peerId(int key) {
    final id = _gives('peer_id', (text, length) => _peerId(key, text, length)).bytes;
    return utf8.decode(id!);
  }

  /// The key's public half as its 44-byte `SubjectPublicKeyInfo`.
  Uint8List peerSpki(int key) {
    final out = malloc<Uint8>(44);
    try {
      final status = _peerSpki(key, out, 44);
      if (status != statusOk) throw CanoaNativeError('peer_spki', status);
      return Uint8List.fromList(out.asTypedList(44));
    } finally {
      malloc.free(out);
    }
  }

  int _startRun(String name, int Function(int, Pointer<Uint8>, int, Pointer<Uint64>) call, int key, String text) {
    final out = malloc<Uint64>();
    try {
      final status = _withBytes(Uint8List.fromList(utf8.encode(text)), (pointer, length) => call(key, pointer, length, out));
      if (status != statusOk) throw CanoaNativeError(name, status);
      return out.value;
    } finally {
      malloc.free(out);
    }
  }

  /// Starts a proof that the host is the one whose peer id is [expected], and answers the run. [statusBadArgument] says [expected]
  /// is no peer id.
  int peerProve(int key, String expected) => _startRun('peer_prove', _peerProve, key, expected);

  /// Starts a PIN pairing by the typed [pin], and answers the run. [statusBadArgument] says [pin] is no PIN.
  int peerPair(int key, String pin) => _startRun('peer_pair', _peerPair, key, pin);

  /// Gives [run] the host's last message (null for the first step). Answers [statusOk], or [statusRefused] when the run ended in a
  /// refusal, which [peerFailure] explains and after which [peerTake] still gives what the run had to tell the host.
  int peerStep(int run, Uint8List? received) {
    final status = _withBytes(received, (pointer, length) => _peerStep(run, pointer, length));
    if (status != statusOk && status != statusRefused) throw CanoaNativeError('peer_step', status);
    return status;
  }

  /// The next message [run] has to send, or null when it has none.
  Uint8List? peerTake(int run) => _gives('peer_take', (text, length) => _peerTake(run, text, length)).bytes;

  /// The id [run] proved or learned, or null until it has.
  String? peerProved(int run) {
    final id = _gives('peer_proved', (text, length) => _peerProved(run, text, length)).bytes;
    return id == null ? null : utf8.decode(id);
  }

  /// Why [run] ended in a refusal, or null while it has not.
  String? peerFailure(int run) {
    final why = _gives('peer_failure', (text, length) => _peerFailure(run, text, length)).bytes;
    return why == null ? null : utf8.decode(why);
  }

  /// The session a finished proof ended in, taken once, with the host's 44-byte `SubjectPublicKeyInfo`; null ([statusNoEntry]) for a
  /// pairing, a proof not finished, a failed run or a session already taken.
  ({int session, Uint8List spki})? peerSession(int run) {
    final session = malloc<Uint64>();
    final spki = malloc<Uint8>(44);
    try {
      final status = _peerSession(run, session, spki, 44);
      if (status == statusNoEntry) return null;
      if (status != statusOk) throw CanoaNativeError('peer_session', status);
      return (session: session.value, spki: Uint8List.fromList(spki.asTypedList(44)));
    } finally {
      malloc.free(session);
      malloc.free(spki);
    }
  }

  /// [message] as the next record for the peer of [session].
  Uint8List peerSeal(int session, Uint8List message) =>
      _withBytes(message, (pointer, length) => _gives('peer_seal', (text, out) => _peerSeal(session, pointer, length, text, out)).bytes!);

  /// The message in [record], the next one the peer sent; null when it is the peer's close. [statusRefused] (a record that is not the
  /// next, or was altered, which ends the session) throws.
  Uint8List? peerOpen(int session, Uint8List record) => _withBytes(
    record,
    (pointer, length) => _gives('peer_open', (text, out) => _peerOpen(session, pointer, length, text, out), also: const {statusEnded}).bytes,
  );

  /// The record that ends this side of [session].
  Uint8List peerClose(int session) => _gives('peer_close', (text, length) => _peerClose(session, text, length)).bytes!;

  /// X25519 of the key's private half with [point], the static key of a host some proof by that key proved here and no other:
  /// [statusRefused] throws. The result is for a binding, to be used and dropped.
  Uint8List peerAgree(int key, Uint8List point) {
    final out = malloc<Uint8>(32);
    try {
      final status = _withBytes(point, (pointer, length) => _peerAgree(key, pointer, length, out, 32));
      if (status != statusOk) throw CanoaNativeError('peer_agree', status);
      return Uint8List.fromList(out.asTypedList(32));
    } finally {
      out.asTypedList(32).fillRange(0, 32, 0);
      malloc.free(out);
    }
  }

  /// Forgets a key, a run or a session; a number the library does not know is ignored.
  void peerFree(int handle) {
    final status = _peerFree(handle);
    if (status != statusOk && status != statusUnknownPeer) throw CanoaNativeError('peer_free', status);
  }
}
