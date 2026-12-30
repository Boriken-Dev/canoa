// One isolation fixture for every app test against a real host (a child `canoa` process or the in-process `canoa_ffi` library):
// gives the host its own PATH (system folders and stand-ins alone), program settings, vendor homes, Store folder and a refusing
// loopback proxy, so a test never finds or starts Claude Code, Codex or any other agent installed on this computer, never reads
// the person's configuration or logins, and never reaches the network.
import 'dart:async';
import 'dart:convert';
import 'dart:io';

import 'package:canoa/desktop/host_tool_io.dart' show ProcessHostTool;

import 'own_environment.dart';

/// Known agent executable names that must never leak onto the sandbox's `PATH` from outside it.
const _agentExecutables = ['claude', 'codex', 'grok', 'pi', 'agy', 'antigravity', 'opencode'];

/// Environment variables that name an executable, a login, an API key or a host home, removed from the host's process environment.
const _clearedVariables = [
  'AGENTIC_PEER_HOME',
  'ANTHROPIC_API_KEY',
  'ANTHROPIC_AUTH_TOKEN',
  'CLAUDE_CODE_OAUTH_TOKEN',
  'CLAUDE_CODE_EXECUTABLE',
  'CODEX_API_KEY',
  'CODEX_EXECUTABLE',
  'OPENAI_API_KEY',
  'GEMINI_API_KEY',
  'GOOGLE_API_KEY',
  'PI_EXECUTABLE',
  'GROK_EXECUTABLE',
  'OPENCODE_EXECUTABLE',
  'AGY_EXECUTABLE',
  'ANTIGRAVITY_EXECUTABLE',
];

/// Safe operating-system variables copied into a clean child process environment when `includeParentEnvironment` is false.
const _windowsSystemVars = [
  'SystemRoot',
  'WINDIR',
  'COMSPEC',
  'PATHEXT',
  'SystemDrive',
  'OS',
  'PROCESSOR_ARCHITECTURE',
  'PROCESSOR_IDENTIFIER',
  'NUMBER_OF_PROCESSORS',
  'RUST_LOG',
  'RUST_BACKTRACE',
];

const _posixSystemVars = [
  'LANG',
  'LC_ALL',
  'TERM',
  'TZ',
  'USER',
  'LOGNAME',
  'SHELL',
  'RUST_LOG',
  'RUST_BACKTRACE',
];

/// The loopback names that bypass the refusing proxy.
const _noProxy = 'localhost,127.0.0.1,::1,[::1]';

/// Case-insensitive lookup on Windows, exact on POSIX.
String? _lookup(Map<String, String> env, String name) {
  if (env.containsKey(name)) return env[name];
  if (!Platform.isWindows) return null;
  final upper = name.toUpperCase();
  for (final MapEntry(:key, :value) in env.entries) {
    if (key.toUpperCase() == upper) return value;
  }
  return null;
}

/// Whether [variable] is an agent executable override (`COQUI_ACP_*_EXECUTABLE`) or a cleared credential/session variable.
bool _strippedInProcess(String variable) {
  final upper = variable.toUpperCase();
  if (notForATest(variable)) return true;
  if (upper.startsWith('COQUI_ACP_')) return true;
  return _clearedVariables.contains(upper);
}

/// Whether [dir] holds any installed agent executable, so a `git` lookup never accidentally pulls in a user's agent bin folder.
bool _containsAgent(String dir) {
  final suffixes = Platform.isWindows ? const ['.exe', '.cmd', '.bat', ''] : const [''];
  for (final agent in _agentExecutables) {
    for (final suffix in suffixes) {
      if (File('$dir${Platform.pathSeparator}$agent$suffix').existsSync()) return true;
    }
  }
  return false;
}

/// Finds a directory holding `git` on the host's original PATH without pulling in any folder that holds an agent executable.
String? _gitBinDir(Map<String, String> sourceEnv) {
  final rawPath = _lookup(sourceEnv, 'PATH') ?? '';
  final sep = Platform.isWindows ? ';' : ':';
  final name = Platform.isWindows ? 'git.exe' : 'git';
  String? fallback;
  for (final entry in rawPath.split(sep)) {
    final dir = entry.trim();
    if (dir.isEmpty) continue;
    if (!File('$dir${Platform.pathSeparator}$name').existsSync()) continue;
    if (_containsAgent(dir)) continue;
    // On Windows, `...\Git\cmd` contains only git wrappers and nothing else.
    if (Platform.isWindows && dir.toLowerCase().endsWith(r'\git\cmd')) return dir;
    fallback ??= dir;
  }
  return fallback;
}

/// Loopback HTTP proxy that refuses every non-loopback dial with 403 and records the request line.
final class _RefusingProxy {
  _RefusingProxy._(this._server);

  final ServerSocket _server;
  final dials = <String>[];

  int get port => _server.port;
  String get url => 'http://127.0.0.1:$port';

  static Future<_RefusingProxy> start() async {
    final server = await ServerSocket.bind(InternetAddress.loopbackIPv4, 0);
    final proxy = _RefusingProxy._(server);
    server.listen(proxy._handle, onError: (Object _) {});
    return proxy;
  }

  Future<void> _handle(Socket socket) async {
    final buffer = <int>[];
    final done = Completer<void>();
    late final StreamSubscription<List<int>> sub;
    sub = socket.listen(
      (chunk) {
        for (final byte in chunk) {
          if (byte == 10 || buffer.length >= 1024) {
            if (!done.isCompleted) done.complete();
            return;
          }
          if (byte != 13) buffer.add(byte);
        }
      },
      onDone: () {
        if (!done.isCompleted) done.complete();
      },
      onError: (Object _) {
        if (!done.isCompleted) done.complete();
      },
    );
    await done.future.timeout(const Duration(seconds: 2), onTimeout: () {});
    await sub.cancel();
    final line = utf8.decode(buffer, allowMalformed: true).trim();
    dials.add(line.isEmpty ? '<empty request>' : line);
    try {
      socket.write('HTTP/1.1 403 Forbidden\r\nContent-Length: 0\r\nConnection: close\r\n\r\n');
      await socket.flush();
    } on Object {
      // The peer closed before reading the refusal.
    } finally {
      socket.destroy();
    }
  }

  Future<void> close() => _server.close();
}

/// Isolated filesystem layout, PATH, program settings, vendor homes, Store folder and refusing loopback proxy for a real host.
final class HostSandbox {
  HostSandbox._(
    this._proxy,
    this._previousProcessEnv, {
    required this.dir,
    required this.ownsDir,
    required this.withGit,
    required this.extraBins,
  });

  final Directory dir;
  final bool ownsDir;
  final bool withGit;
  final List<String> extraBins;
  final _RefusingProxy _proxy;
  Map<String, String?>? _previousProcessEnv;
  bool _closed = false;

  String get root => dir.path.replaceAll(r'\', '/');
  String get homeDir => '$root/home';
  String get peerHome => '$root/peers';
  String get binDir => '$root/bin';
  String get dataDir => '$root/data';
  String get configDir => '$root/config';
  String get cacheDir => '$root/cache';
  String get stateDir => '$root/state';
  String get documentsDir => '$root/documents';
  String get installedDir => '$root/installed';
  String get systemDir => '$root/system';
  String get tempDir => '$root/t';
  String get claudeDir => '$root/claude';
  String get codexDir => '$root/codex';
  String get piDir => '$root/pi';
  String get grokDir => '$root/grok';
  String get emptyConfigPath => '$root/empty.cfg';

  /// The refusing loopback proxy address every host in this sandbox is given.
  String get proxyUrl => _proxy.url;

  /// Where a host built with the test guard writes what it refuses to dial, in place of ending itself.
  String get dialLog => '$root/dials.log';

  /// Every outbound request refused so far: by this sandbox's proxy, and by the guard of a host built for tests.
  List<String> get dials {
    final log = File(dialLog);
    return List.unmodifiable([..._proxy.dials, if (log.existsSync()) ...log.readAsLinesSync()]);
  }

  /// Creates the sandbox folders, starts the refusing proxy, and when [inProcess] is true applies the sandbox to this process's
  /// OS environment (restored on [close]) so an in-process `canoa_ffi` host sees the same isolation as a child `canoa` process.
  static Future<HostSandbox> start({
    Directory? dir,
    bool withGit = false,
    bool inProcess = false,
    List<String> extraBins = const [],
    Map<String, String> overrides = const {},
    String prefix = 'canoa-host-sandbox-',
  }) async {
    final ownsDir = dir == null;
    final rootDir = dir ?? await Directory.systemTemp.createTemp(prefix);
    final root = rootDir.path.replaceAll(r'\', '/');
    for (final sub in [
      'home',
      'peers',
      'bin',
      'data',
      'config',
      'cache',
      'state',
      'documents',
      'installed',
      'system',
      't',
      'claude',
      'codex',
      'pi',
      'grok',
    ]) {
      Directory('$root/$sub').createSync(recursive: true);
    }
    final emptyCfg = File('$root/empty.cfg');
    if (!emptyCfg.existsSync()) emptyCfg.writeAsStringSync('');
    final proxy = await _RefusingProxy.start();
    final sandbox = HostSandbox._(
      proxy,
      null,
      dir: rootDir,
      ownsDir: ownsDir,
      withGit: withGit,
      extraBins: List.unmodifiable(extraBins),
    );
    if (inProcess) {
      sandbox.applyToProcess(overrides: overrides);
    }
    return sandbox;
  }

  /// Copies [sourceBinary] into [binDir] under [name] (adding `.exe` on Windows when absent) and returns its normalized path.
  String placeStandin(String name, String sourceBinary) {
    final fileName = Platform.isWindows && !name.toLowerCase().endsWith('.exe') ? '$name.exe' : name;
    final dest = '$binDir/$fileName';
    File(sourceBinary).copySync(dest);
    return dest;
  }

  /// Builds the isolated `PATH` for this sandbox: [binDir], [extraBins], OS system directories, and optionally git's folder.
  String buildPath({bool includeGit = false, List<String> moreBins = const []}) {
    final sep = Platform.isWindows ? ';' : ':';
    final systemRoot = _lookup(Platform.environment, 'SystemRoot') ?? r'C:\Windows';
    final entries = <String>[
      binDir,
      ...extraBins,
      ...moreBins,
      if (Platform.isWindows) ...[
        '$systemRoot\\System32',
        systemRoot,
        '$systemRoot\\System32\\WindowsPowerShell\\v1.0',
      ] else ...[
        '/usr/bin',
        '/bin',
      ],
    ];
    if (withGit || includeGit) {
      final gitDir = _gitBinDir(Platform.environment);
      if (gitDir != null && !entries.any((e) => e.toLowerCase() == gitDir.toLowerCase())) {
        entries.add(gitDir);
      }
    }
    return entries.join(sep);
  }

  /// The core sandbox variables shared by child hosts and in-process `canoa_ffi` hosts.
  Map<String, String> _sandboxVars({
    String? peerHome,
    String? config,
    bool includeGit = false,
    List<String> moreBins = const [],
    Map<String, String> overrides = const {},
  }) => {
    'PATH': buildPath(includeGit: includeGit, moreBins: moreBins),
    'HOME': homeDir,
    'USERPROFILE': homeDir,
    'APPDATA': configDir,
    'LOCALAPPDATA': dataDir,
    'XDG_CONFIG_HOME': configDir,
    'XDG_DATA_HOME': dataDir,
    'XDG_CACHE_HOME': cacheDir,
    'XDG_STATE_HOME': stateDir,
    'XDG_DOCUMENTS_DIR': documentsDir,
    'CLAUDE_CONFIG_DIR': claudeDir,
    'CODEX_HOME': codexDir,
    'PI_CODING_AGENT_DIR': piDir,
    'GROK_HOME': grokDir,
    'CANOA_INSTALLED_DIR': installedDir,
    if (Platform.isWindows) 'PROGRAMDATA': systemDir,
    'AGENTIC_PEER_HOME': peerHome ?? this.peerHome,
    'CANOA_CONFIG': config ?? emptyConfigPath,
    'CANOA_CREDENTIAL_STORE': 'memory',
    'PYTHON_MANAGER_AUTOMATIC_INSTALL': '0',
    'PSModuleAnalysisCachePath': '$root/ModuleAnalysisCache',
    'HTTP_PROXY': proxyUrl,
    'HTTPS_PROXY': proxyUrl,
    'ALL_PROXY': proxyUrl,
    'http_proxy': proxyUrl,
    'https_proxy': proxyUrl,
    'all_proxy': proxyUrl,
    'NO_PROXY': _noProxy,
    'no_proxy': _noProxy,
    'CANOA_TEST_PROCESS': '1',
    'CANOA_DIAL_LOG': dialLog,
    ...overrides,
  };

  /// Complete environment map for a child host process started with `includeParentEnvironment: false`.
  Map<String, String> environment({
    String? peerHome,
    String? config,
    bool includeGit = false,
    List<String> moreBins = const [],
    Map<String, String> overrides = const {},
    Set<String> unset = const {},
  }) {
    final env = <String, String>{};
    final baseline = Platform.isWindows ? _windowsSystemVars : _posixSystemVars;
    for (final name in baseline) {
      final value = _lookup(Platform.environment, name);
      if (value != null && value.isNotEmpty) env[name] = value;
    }
    if (Platform.isWindows) {
      env['TEMP'] = tempDir;
      env['TMP'] = tempDir;
    } else {
      env['TMPDIR'] = tempDir;
      env.putIfAbsent('SHELL', () => '/bin/sh');
    }
    env.addAll(
      _sandboxVars(
        peerHome: peerHome,
        config: config,
        includeGit: includeGit,
        moreBins: moreBins,
        overrides: overrides,
      ),
    );
    for (final name in unset) {
      env.remove(name);
    }
    return env;
  }

  /// Applies this sandbox to the current process's OS environment so an in-process `canoa_ffi` host sees it.
  /// Restored automatically when [close] runs.
  void applyToProcess({Map<String, String> overrides = const {}, Set<String> unset = const {}}) {
    final changes = <String, String?>{};
    for (final key in ownVariables().keys) {
      if (_strippedInProcess(key)) changes[key] = null;
    }
    for (final key in _clearedVariables) {
      changes[key] = null;
    }
    final vars = _sandboxVars(overrides: overrides);
    // Keep AGENTIC_PEER_HOME and CANOA_CONFIG unset in-process unless explicitly overridden, so LibraryHostTool's own `home`
    // and `--config` arguments remain authoritative while still preventing any inherited values from leaking.
    if (!overrides.containsKey('AGENTIC_PEER_HOME')) vars.remove('AGENTIC_PEER_HOME');
    if (!overrides.containsKey('CANOA_CONFIG')) vars.remove('CANOA_CONFIG');
    for (final MapEntry(:key, :value) in vars.entries) {
      changes[key] = value;
    }
    for (final key in unset) {
      changes[key] = null;
    }
    final snapshot = setProcessEnvironment(changes);
    _previousProcessEnv ??= snapshot;
  }

  /// Starts [binary] with this sandbox's isolated environment (`includeParentEnvironment: false`).
  Future<Process> startProcess(
    String binary,
    List<String> args, {
    String? peerHome,
    String? config,
    bool includeGit = false,
    List<String> moreBins = const [],
    Map<String, String> overrides = const {},
    Set<String> unset = const {},
  }) => Process.start(
    binary,
    args,
    environment: environment(
      peerHome: peerHome,
      config: config,
      includeGit: includeGit,
      moreBins: moreBins,
      overrides: overrides,
      unset: unset,
    ),
    includeParentEnvironment: false,
  );

  /// Runs [binary] to completion with this sandbox's isolated environment (`includeParentEnvironment: false`).
  Future<ProcessResult> runProcess(
    String binary,
    List<String> args, {
    String? peerHome,
    String? config,
    bool includeGit = false,
    List<String> moreBins = const [],
    Map<String, String> overrides = const {},
    Set<String> unset = const {},
  }) => Process.run(
    binary,
    args,
    environment: environment(
      peerHome: peerHome,
      config: config,
      includeGit: includeGit,
      moreBins: moreBins,
      overrides: overrides,
      unset: unset,
    ),
    includeParentEnvironment: false,
  );

  /// A [ProcessHostTool] running [binary] inside this sandbox (`includeParentEnvironment: false`).
  ProcessHostTool hostTool(
    String binary, {
    String? peerHome,
    String? config,
    bool includeGit = false,
    List<String> moreBins = const [],
    Map<String, String> overrides = const {},
    Set<String> unset = const {},
  }) => ProcessHostTool(
    binary,
    environment: environment(
      peerHome: peerHome,
      config: config,
      includeGit: includeGit,
      moreBins: moreBins,
      overrides: overrides,
      unset: unset,
    ),
    includeParentEnvironment: false,
  );

  /// Closes the refusing proxy, restores the process environment if applied, removes [dir] when owned, and fails if any outbound
  /// dial was caught (unless [checkNoDials] is false).
  Future<void> close({bool checkNoDials = true}) async {
    if (_closed) return;
    _closed = true;
    // Read before the folder that holds the guard's log goes.
    final refused = dials;
    await _proxy.close();
    if (_previousProcessEnv case final previous?) {
      restoreProcessEnvironment(previous);
      _previousProcessEnv = null;
    }
    if (ownsDir) {
      for (var tries = 0; tries < 15; tries++) {
        try {
          if (dir.existsSync()) dir.deleteSync(recursive: true);
          break;
        } on FileSystemException {
          await Future<void>.delayed(const Duration(milliseconds: 200));
        }
      }
    }
    if (checkNoDials && refused.isNotEmpty) {
      throw StateError('a host test tried to reach the network: $refused');
    }
  }
}
