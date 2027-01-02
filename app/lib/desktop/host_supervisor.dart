import 'dart:async';
import 'dart:convert';
import 'dart:math' as math;

import 'package:flutter/foundation.dart';
import 'package:canoa_client/control/program_link.dart';

import '../brand.dart';
import '../config/canoa_config_file.dart' show hostConfigArgs;
import 'host_tool.dart';
import 'registration.dart';

enum HostPhase {
  /// This build carries no host.
  absent,

  /// Left off, by canoa.cfg's `[desktop] local_host` or `--no-local-host`.
  off,

  /// Running, with nothing in canoa.cfg to host; or canoa.cfg has no place on this computer.
  idle,
  starting,
  running,

  /// It ended on its own, and starts again after [HostSupervisor.retryIn].
  waiting,

  /// canoa.cfg is wrong for it; it starts again only when told to.
  failed,

  /// Another host runs on this home, and [HostSupervisor.problem] says which; it starts only when told to, so that the two
  /// never take turns.
  held,
  stopped,
}

/// The most of the host's standard error kept, for saying why it ended.
const int maxHostLog = 16 * 1024;

/// How long the host has to end after its input closes before it is killed: longer than the host gives its agents.
const Duration hostLeaving = Duration(seconds: 8);

/// A `canoa` command that did not succeed, in its words.
final class HostCommandFailed implements Exception {
  const HostCommandFailed(this.message);
  final String message;
  @override
  String toString() => message;
}

/// `pair` running: the PIN it shows, until a native client uses it, it fails, or it is cancelled.
final class HostPairing {
  HostPairing._(this._cancel, this.pin, this.hostId, this.method, this.url, this.paired, {this.native = false});

  /// A pairing the host shows over its control channel, as a served page asks it: [cancel] ends it with the PIN unused.
  HostPairing.over({
    required String pin,
    required String hostId,
    required String url,
    required Future<String> paired,
    required void Function() cancel,
    String? method,
    bool native = false,
  }) : this._(cancel, pin, hostId, method, url, paired, native: native);

  /// Whether this is the browser extension's pairing, which has no address to dial: the extension reaches it through its
  /// native messaging host.
  final bool native;

  final void Function() _cancel;
  final String pin;

  /// The host's peer id, which the other side shows once it has paired.
  final String hostId;

  /// The proof the host runs, `noise` or `webcrypto`; null from a host that does not say.
  final String? method;

  /// Where the other side dials.
  final String url;

  /// The id of the key that paired; an error once the PIN is used up, expires or is cancelled.
  final Future<String> paired;

  static Future<HostPairing> _start(HostChild child) async {
    final paired = Completer<String>();
    final shown = Completer<Map<Object?, Object?>>();
    final said = StringBuffer();
    child.errors.listen((line) {
      final text = hostSaid(line);
      if (text != null) said.write(text);
    });
    child.lines.listen((line) {
      final Object? value;
      try {
        value = jsonDecode(line);
      } on FormatException {
        return;
      }
      if (value is! Map) return;
      if (!shown.isCompleted) {
        shown.complete(value);
      } else if (value['paired'] is String && !paired.isCompleted) {
        paired.complete(value['paired'] as String);
      }
    });
    unawaited(
      child.exitCode.then((code) {
        final why = HostCommandFailed(said.isEmpty ? 'pairing ended with status $code' : said.toString());
        if (!shown.isCompleted) shown.completeError(why);
        if (!paired.isCompleted) paired.completeError(why);
      }),
    );
    final first = await shown.future.timeout(
      const Duration(seconds: 20),
      onTimeout: () {
        child.kill();
        throw const HostCommandFailed('${Brand.program} did not show a PIN');
      },
    );
    final native = first['native'] == true;
    final [pin, hostId, url] = [first['pin'], first['peer'], native ? '' : first['url']];
    if (pin is! String || hostId is! String || url is! String) {
      child.kill();
      throw const HostCommandFailed('${Brand.program} showed no PIN');
    }
    // Nobody may be waiting on it when it is cancelled.
    unawaited(paired.future.then((_) {}, onError: (Object _) {}));
    final method = first['method'];
    return HostPairing._(child.kill, pin, hostId, method is String ? method : null, url, paired.future, native: native);
  }

  /// Ends the pairing; the PIN can no longer be used.
  void cancel() => _cancel();
}

/// Runs this app's own host: started when the app starts, whatever canoa.cfg names, started again with a growing pause when
/// it ends on its own, and ended, with every agent it started, when the app quits.
class HostSupervisor extends ChangeNotifier {
  HostSupervisor(
    this.tool, {
    this.off = false,
    this.browserLaunch,
    this.firstPause = const Duration(seconds: 1),
    this.longestPause = const Duration(minutes: 1),
    this.steady = const Duration(seconds: 30),
    this.errorDrain = const Duration(seconds: 2),
    DateTime Function()? clock,
  }) : _clock = clock ?? DateTime.now;

  /// Null in a build that carries none: nothing can be hosted.
  final HostTool? tool;

  /// Whether the person left the host off: it never starts, though keys can still be managed.
  final bool off;

  /// The program the browser extension's Start button runs, when this app should let the extension use it: the app registers
  /// itself as the extension's native messaging host, once, when it first applies canoa.cfg. Null registers nothing.
  final String? browserLaunch;
  bool _registered = false;
  String? _linkProgram;
  Future<ProgramLink>? _linked;

  /// The standalone program that opened this app can link us to a host already holding this home.
  void useLinkProgram(String? program) => _linkProgram ??= program;

  bool get linksToRunningHost => _phase == HostPhase.held && _linkProgram != null;

  Future<HostLink> openAppLink(String name) async {
    if (!linksToRunningHost) return openLink(name);
    final pending = _linked ??= _startLink();
    return (await pending).open(name, another: true);
  }

  Future<ProgramLink> _startLink() {
    late final Future<ProgramLink> pending;
    void forget() {
      if (identical(_linked, pending)) _linked = null;
    }
    pending = ProgramLink.start(
      _linkProgram!,
      arguments: ['link', ...hostConfigArgs(_configPath!)],
    ).then((link) {
      unawaited(link.ended.then((_) => forget()));
      return link;
    }, onError: (Object error, StackTrace trace) {
      forget();
      Error.throwWithStackTrace(error, trace);
    });
    return pending;
  }

  Future<void> _endLink() async {
    final pending = _linked;
    _linked = null;
    try {
      await (await pending)?.close();
    } on Object {
      // A link that failed to start has no process left to close.
    }
  }

  /// The pause after the first unplanned end, doubled for each one after, up to [longestPause].
  final Duration firstPause, longestPause;

  /// How long a run must last for the next end to count as a first one again.
  final Duration steady;

  /// How long, after the host ends, its standard error may take to close, so its last words reach the reason shown.
  final Duration errorDrain;
  final DateTime Function() _clock;

  HostPhase _phase = HostPhase.stopped;
  HostPhase get phase => tool == null ? HostPhase.absent : (off ? HostPhase.off : _phase);

  /// What the entries are listening on, while running, and the host's own sources, which listen on nothing.
  List<HostListening> get listening => List.unmodifiable(_listening);

  /// The entries a client on the network can reach.
  List<HostListening> get served => List.unmodifiable(_listening.where((entry) => !entry.local && entry.kind != 'control'));
  final List<HostListening> _listening = [];

  /// The host's peer id, once it has said it.
  String? get peerId => _listening.isEmpty ? _peerId : _listening.first.peer;
  String? _peerId;

  /// The proof the host runs, `noise` or `webcrypto`, once it has said it.
  String? get peerMethod => _listening.isEmpty ? _peerMethod : _listening.first.method;
  String? _peerMethod;

  /// Why it last ended or could not start, in its own words.
  String? get problem => _problem;
  String? _problem;

  /// How many times in a row it has ended on its own.
  int get restarts => _restarts;
  int _restarts = 0;

  /// When it starts again, while [phase] is [HostPhase.waiting].
  DateTime? get retryAt => _retryAt;
  DateTime? _retryAt;

  /// What the running host said on its standard error, its latest [maxHostLog] characters.
  String get log => _log.toString();

  /// The running host's process id.
  int? get pid => _child?.pid;
  final StringBuffer _log = StringBuffer();

  String? _configPath;
  HostChild? _child;

  /// Whether it gave up on a host that did not end in time, which in this process may still hold the home.
  bool _gaveUpOnOne = false;

  /// How many hosts it gave up on in all, for a test to fail on: a host that stops as it should is never one.
  @visibleForTesting
  int get gaveUp => _gaveUp;
  int _gaveUp = 0;
  Timer? _retry;
  DateTime? _startedAt;
  int _generation = 0;

  /// Serves canoa.cfg at [configPath], whatever it names: called when the app starts, and with the file as saved after
  /// every change.
  Future<void> apply({required String? configPath}) async {
    _configPath = configPath;
    unawaited(_registerForBrowser());
    await _end();
    _restarts = 0;
    _problem = null;
    if (tool == null || off) return notifyListeners();
    if (configPath == null) {
      _phase = HostPhase.idle;
      return notifyListeners();
    }
    await _start();
  }

  /// A connection to the entry [name] of the running host from inside this process, with no socket and no proof. Throws
  /// [HostCommandFailed] when no host is running here, or it does not serve [name] now.
  HostLink openLink(String name) {
    final child = _child;
    if (child is! HostLinks) throw const HostCommandFailed('no host runs in this process');
    try {
      return (child as HostLinks).openLink(name);
    } on Object catch (error) {
      throw HostCommandFailed('${Brand.program} is not serving $name here now: $error');
    }
  }

  /// Starts again at once, as a person asks after fixing what was wrong.
  Future<void> restart() async {
    await _end();
    _restarts = 0;
    if (tool != null && !off && _configPath != null) await _start();
  }

  /// Ends the host and every agent it started. Nothing starts it again until [apply] or [restart].
  Future<void> stop() async {
    await _end();
    _phase = HostPhase.stopped;
    notifyListeners();
  }

  /// The pause before starting again after [ends] unplanned ends in a row.
  Duration pauseAfter(int ends) {
    final doubled = firstPause * math.pow(2, math.max(0, ends - 1)).toInt();
    return doubled > longestPause ? longestPause : doubled;
  }

  Future<void> _start() async {
    final generation = ++_generation;
    _phase = HostPhase.starting;
    _listening.clear();
    _retryAt = null;
    _startedAt = null;
    _log.clear();
    notifyListeners();
    final HostChild child;
    try {
      child = await tool!.start(['serve', ...hostConfigArgs(_configPath!), '--allow-empty', '--local-sources', '--until-stdin-closes', '--supervised']);
    } on Object catch (error) {
      _problem = '${Brand.program} could not start: $error';
      return _ended(generation, null);
    }
    if (generation != _generation) {
      // Ended while it was starting.
      await _close(child);
      return;
    }
    _child = child;
    final own = child.pid;
    _startedAt = _clock();
    final errorsDone = Completer<void>();
    child.errors.listen(
      _keep,
      onDone: () {
        if (!errorsDone.isCompleted) errorsDone.complete();
      },
    );
    child.lines.listen((line) {
      if (generation != _generation) return;
      final entry = HostListening.parse(line);
      if (entry == null) return _ready(line);
      _listening.add(entry);
      _peerId = entry.peer;
      _peerMethod = entry.method;
      // The host's own sources are served to this process only, so they do not make it a host to anyone.
      if (!entry.local) _phase = HostPhase.running;
      notifyListeners();
    });
    // Its status can come before its last line on standard error, which says why: wait for that to close, within a bound.
    unawaited(
      child.exitCode.then((code) async {
        await errorsDone.future.timeout(errorDrain, onTimeout: () {});
        _ended(generation, code, own);
      }),
    );
  }

  /// The line after the entries, which says the host is up even with none, and who it is.
  void _ready(String line) {
    final Object? value;
    try {
      value = jsonDecode(line);
    } on FormatException {
      return;
    }
    if (value is! Map || value['ready'] != true) return;
    _gaveUpOnOne = false;
    if (value['peer'] case final String peer) _peerId = peer;
    if (value['method'] case final String method) _peerMethod = method;
    _phase = _listening.any((entry) => !entry.local) ? HostPhase.running : HostPhase.idle;
    notifyListeners();
  }

  void _keep(String line) {
    _log.writeln(line);
    if (_log.length > maxHostLog) {
      final kept = _log.toString();
      _log
        ..clear()
        ..write(kept.substring(kept.length - maxHostLog));
    }
  }

  /// [own] is the process the host ran in. A home held there after a host was given up on is held by that host, which ends in
  /// time: it is waited out like any end rather than shown as another host.
  void _ended(int generation, int? code, [int? own]) {
    if (generation != _generation) return;
    _child = null;
    _listening.clear();
    if (code != null) {
      final said = const LineSplitter().convert(_log.toString()).map(hostSaid).nonNulls;
      _problem = said.isEmpty ? '${Brand.program} ended with status $code' : said.last;
    }
    // Status 2 is a wrong canoa.cfg or invocation: the same file fails the same way, so it waits for a person.
    if (code == 2) {
      _phase = HostPhase.failed;
      return notifyListeners();
    }
    final heldByTheOneGivenUp = _gaveUpOnOne && own != null && (_problem?.contains('(process $own)') ?? false);
    if (code == statusHeld && !heldByTheOneGivenUp) {
      _phase = HostPhase.held;
      return notifyListeners();
    }
    final ranFor = _startedAt == null ? Duration.zero : _clock().difference(_startedAt!);
    _restarts = ranFor >= steady ? 1 : _restarts + 1;
    final pause = pauseAfter(_restarts);
    _phase = HostPhase.waiting;
    _retryAt = _clock().add(pause);
    _retry = Timer(pause, () {
      if (generation == _generation) unawaited(_start());
    });
    notifyListeners();
  }

  Future<void> _end() async {
    _generation++;
    _retry?.cancel();
    _retry = null;
    _retryAt = null;
    _listening.clear();
    final child = _child;
    _child = null;
    if (_linked != null) await _endLink();
    if (child != null) await _close(child);
  }

  /// Closing its input lets it end its agents itself; killing is for a host that does not.
  Future<void> _close(HostChild child) async {
    await child.closeInput();
    await child.exitCode.timeout(
      hostLeaving,
      onTimeout: () {
        _gaveUpOnOne = true;
        _gaveUp++;
        child.kill();
        return child.exitCode;
      },
    );
  }

  /// What the status line says while the host runs.
  String get runningSaid => 'Hosting, on this computer only.';

  /// Whether this supervisor can list, pair and remove keys and show a PIN: it runs a host of its own, or reaches one that lets it.
  bool get managesKeys => tool != null;

  /// The keys the host's trust store holds, paired first.
  Future<List<HostKey>> keys() async {
    final listed = await _command(['peers', '--format', 'json']);
    final keys = HostKey.parseAll(listed.stdout);
    return [...keys.where((key) => key.accepted), ...keys.where((key) => !key.accepted)];
  }

  /// Pairs a waiting key, as one of the person's own devices when [own]. Only a person's choice calls this: nothing is accepted by
  /// itself.
  Future<void> accept(String id, {bool own = false}) => _command(['accept', if (own) '--own', '--', id]);

  /// Marks a paired key as one of the person's own devices, or takes the mark away.
  Future<void> setOwn(String id, bool own) => _command(['own', if (!own) '--off', '--', id]);

  /// Removes a key, paired or waiting. A link it holds ends within about a second.
  Future<void> revoke(String id) => _command(['revoke', '--', id]);

  /// What is wrong with canoa.cfg at [configPath] for the host, in its words, or null when nothing is.
  Future<String?> check(String configPath) async {
    final tool = this.tool;
    if (tool == null) return 'this build carries no host';
    final checked = await tool.run(['check', '--config', configPath]);
    return checked.exitCode == 0 ? null : _said(checked);
  }

  /// Lets the browser extension find this app: the native messaging host is this program, and Start runs [browserLaunch]. A
  /// computer with no Chrome, Chromium or Edge profile says so and nothing else is affected.
  Future<void> _registerForBrowser() async {
    final launch = browserLaunch;
    final tool = this.tool;
    if (launch == null || tool == null || _registered || !registersWithComputer) return;
    _registered = true;
    try {
      await tool.run(['native', 'install', '--launch', launch]);
    } on Object {
      // Not a reason to stop hosting.
    }
  }

  /// Shows a PIN the browser extension on this computer pairs with, through its native messaging host.
  Future<HostPairing> pairBrowser() async {
    final tool = this.tool;
    if (tool == null) throw const HostCommandFailed('this build carries no host');
    return HostPairing._start(await tool.start(['pair', '--native', '--until-stdin-closes']));
  }

  /// Shows a PIN a native client pairs with, or a browser page of the person's own when [own]. One wrong try ends it.
  Future<HostPairing> pair({bool own = false}) async {
    final tool = this.tool;
    if (tool == null) throw const HostCommandFailed('this build carries no host');
    return HostPairing._start(await tool.start(['pair', if (own) '--own', '--until-stdin-closes']));
  }

  Future<HostOutput> _command(List<String> args) async {
    final tool = this.tool;
    if (tool == null) throw const HostCommandFailed('this build carries no host');
    final ran = await tool.run(args);
    if (ran.exitCode != 0) throw HostCommandFailed(_said(ran));
    return ran;
  }

  static String _said(HostOutput output) {
    final lines = const LineSplitter().convert(output.stderr).where((line) => line.trim().isNotEmpty);
    if (lines.isEmpty) return '${Brand.program} ended with status ${output.exitCode}';
    final last = lines.last;
    return hostSaid(last) ?? last;
  }

  @override
  void dispose() {
    _generation++;
    _retry?.cancel();
    final child = _child;
    _child = null;
    unawaited(_endLink());
    if (child != null) unawaited(_close(child));
    super.dispose();
  }
}
