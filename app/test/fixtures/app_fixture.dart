// The app with every outside service a test controls: what sources need, folders, files, the clipboard, starting an agent
// and making worktrees.
import 'dart:io' show Directory;
import 'dart:typed_data';

import 'package:caney/one_app.dart' show SecondStart;
import 'package:flutter/services.dart' show LogicalKeyboardKey;

import 'package:canoa/shell/hosts/host_status.dart' show ConnectionProbe;
import 'package:canoa/shell/canoa_layout.dart';
import 'package:canoa/accounts/accounts_host.dart';
import 'package:canoa/attention/notifier.dart' show Notifier;
import 'package:canoa_client/roles/roles_host.dart';
import 'package:canoa/acp/agent_commands.dart';
import 'package:canoa/acp/browser_connect.dart' show ConnectEndpoint;
import 'package:canoa/acp/local_agent.dart' show InsideFile;
import 'package:coqui_acp_chat_ui/coqui_acp_chat_ui.dart' show ChatDensity, ClipboardReader;
import 'package:canoa/config/canoa_config.dart';
import 'package:canoa/desktop/desktop_shell.dart';
import 'package:canoa/desktop/host_supervisor.dart';
import 'package:canoa/desktop/host_tool.dart';
import 'package:canoa/history/agent_switch.dart' show AgentMoves;
import 'package:canoa/client/client_mode.dart' show ClientMode;
import 'package:canoa/main.dart';
import 'package:caney/caney.dart' show AppWindows, PickAnswer, PickCancelled;
import 'package:canoa/served/served_app.dart' show ServedApp;
import 'package:canoa/session_store.dart';
import 'package:canoa/voice/host_speech.dart' show AudioCapture;
import 'package:canoa/voice/outputs.dart' show VoiceOutputs;
import 'package:canoa/voice/pcm_player.dart' show PcmPlayer;
import 'package:canoa/workspace/open_in.dart' show workspaceOpener;
import 'package:canoa/sources/source_choices.dart';
import 'package:canoa/worktree/worktree.dart';
import 'package:material_ui/material_ui.dart';
import 'package:canoa/config/connection.dart' show Connection;
import 'package:canoa/profile/profile_home.dart' show ProfileHome;
import 'package:canoa/workspace/host_folders.dart' show HostFolders;
import 'package:canoa/workspace/remote_host.dart' show RemoteHost;
import 'package:canoa/extension/local_host.dart';
import 'package:flutter_test/flutter_test.dart';

import 'test_files.dart' show testFiles;
import 'open_host.dart';
import 'scratch_host.dart';
import 'fake_host.dart' show defaultLocalSources, linkedHost;
import 'source_choices.dart';

/// Worktrees that are only counted.
final class CountedWorktrees implements Worktrees {
  final made = <(String, String)>[];
  final removed = <SessionWorktree>[];

  @override
  Future<SessionWorktree> create(String cwd, String branch) async {
    made.add((cwd, branch));
    return SessionWorktree(path: worktreeLocation(cwd, branch), branch: branch, repo: cwd);
  }

  @override
  Future<WorktreeState> status(SessionWorktree worktree) async => const WorktreeState(branch: null, changed: 0, commits: 0);

  @override
  Future<WorktreeRemoval> remove(SessionWorktree worktree, {bool discard = false}) async {
    removed.add(worktree);
    return WorktreeRemoval(branch: worktree.branch, branchKept: false, commits: 0);
  }
}

/// Everything the app would start, counted, and nothing started.
final class Starts {
  final opened = <String>[];

  HostLink open(String name) {
    if (name != '@control') opened.add(name);
    throw StateError('nothing starts in this test');
  }
}

/// What a test puts on the clipboard: the text the composer reads for itself, and on caney's stand-in the files and the picture it
/// reads for a paste key and for the Paste button.
final class FakeClipboard implements ClipboardReader {
  FakeClipboard();

  Uint8List? _image;
  List<String> _files = const [];
  String? _text;

  Uint8List? get copiedImage => _image;
  set copiedImage(Uint8List? value) {
    _image = value;
    _put();
  }

  List<String> get copiedFiles => _files;
  set copiedFiles(List<String> value) {
    _files = value;
    _put();
  }

  String? get copiedText => _text;
  set copiedText(String? value) {
    _text = value;
    _put();
  }

  void _put() => testFiles.copy(paths: _files, picture: _image, text: _text);

  @override
  Future<Uint8List?> image() async => null;
  @override
  Future<List<String>> files() async => const [];
  @override
  Future<String?> text() async => _text;
}

const scripted = AgentCommand(label: 'Scripted', program: 'scripted-agent', args: ['--acp']);

/// The programs each of the host's own sources needs, by name.
const _needs = {'Claude': ['claude'], 'Codex': ['codex'], 'Antigravity': ['agy'], 'Grok': ['grok'], 'Pi': ['pi']};

/// The app on [store] at [size], each outside service the test's. Answers what canoa.cfg was written as.
Future<List<CanoaConfig>> pumpApp(
  WidgetTester tester,
  SessionStore? store, {
  CanoaConfig config = const CanoaConfig(agents: [scripted], density: ChatDensity.verbose),
  Set<String> missing = const {},
  Size size = const Size(1280, 800),
  Future<String?> Function()? pickFolder,
  // The operating system's own folder dialog, which the test's `FileSelectorPlatform` answers.
  bool systemFolders = false,
  bool Function(String folder)? folderExists,
  Future<PickAnswer> Function(BuildContext context)? pickFiles,
  Map<String, int> files = const {},
  ClipboardReader? clipboard,
  HostLink Function(String name)? linked,
  Worktrees? worktrees,
  DesktopShell? shell,
  // The later starts of the app, as a desktop's first start hears them.
  Stream<SecondStart>? starts,
  List<String> arguments = const [],
  Uri? address,
  HostSupervisor? host,
  String? documents,
  ChoicesLoader? askChoices,
  // The app asks the host for choices as it does where nothing stands in for it.
  bool hostChoices = false,
  AppWindows? popoutWindows,
  // What the app's root goes through, as the platform's windows are drawn beside it.
  Widget Function(Widget app)? around,
  AccountsHost? accountsHost,
  RolesHost? rolesHost,
  AgentMoves? agentMoves,
  ServedApp? served,
  ConnectEndpoint? connectEndpoint,
  Future<CanoaConfig> Function()? readConfig,
  Future<List<String>> Function(String folder)? listFolder,
  HostFolders? hostFolders,
  ProfileHome? profileHome,
  // The app's host can start an editor and the file manager, as the desktop's does; a test of an app without one says false.
  bool openIn = true,
  Future<InsideFile?> Function(String folder, String relative)? resolveInside,
  CanoaLayout? layout,
  ConnectionProbe? probe,
  Future<RemoteHost> Function(Connection connection)? openRemote,
  // Where a dictation through the host's speech providers gets its audio; the microphone is never opened in a test.
  AudioCapture? capture,
  // The voices replies are read aloud with, and what plays the audio they hand back; nothing is ever played in a test.
  VoiceOutputs? voiceOutputs,
  PcmPlayer? pcmPlayer,
  // The chat alone, as the extension's panel and an Office pane ask for it.
  ClientMode? mode,
  String? ask,
  // The extension's bridge to the Canoa on this computer, where the app is its panel.
  LocalHostBridge? localHost,
  // What shows the host's notices outside the window; none by default.
  Notifier? notifier,
}) async {
  await tester.binding.setSurfaceSize(size);
  addTearDown(() => tester.binding.setSurfaceSize(null));
  final dir = Directory.systemTemp.createTempSync('canoa-app');
  addTearDown(() => dir.deleteSync(recursive: true));
  // A session with no folder chosen makes its own under Documents: never the person's.
  final home = Directory.systemTemp.createTempSync('canoa-documents');
  addTearDown(() => home.deleteSync(recursive: true));
  final written = <CanoaConfig>[];
  if (openIn && !workspaceOpener.canOpen) workspaceOpener = await OpenHost().opener();
  final app = CanoaApp(
    home: profileHome,
    hostFolders: hostFolders ?? ScratchHost(documents ?? home.path, template: config.sessions.workspace),
    store: store,
    config: config,
    configPath: '${dir.path}/canoa.cfg',
    writeConfig: (changed) async => written.add(changed),
    readConfig: readConfig,
    isGitRepository: (folder) => folder.endsWith('repo'),
    folderExists: folderExists ?? (_) => true,
    listFolder: listFolder,
    resolveInside: resolveInside,
    pickFolder: systemFolders ? null : pickFolder ?? () async => '/work/repo',
    pickFiles: pickFiles ?? (_) async => const PickCancelled(),
    statFile: (path) async => files[path],
    clipboard: clipboard ?? FakeClipboard(),
    worktrees: () => worktrees ?? CountedWorktrees(),
    shell: shell,
    starts: starts,
    arguments: arguments,
    address: address,
    // The host's own sources are listed, and a session on one runs over a link that is the test's.
    host: host ??
        linkedHost(linked ?? (name) => throw StateError('nothing starts in this test: $name'),
            // The commands of canoa.cfg are sources the host serves, and a Settings save that changes them restarts it.
            sources: () => [
              ...defaultLocalSources,
              for (final agent in (written.isEmpty ? config : written.last).agents) (agent.label, null),
            ],
            missing: {
          for (final MapEntry(:key, :value) in _needs.entries)
            if (value.any(missing.contains)) key: [for (final program in value) if (missing.contains(program)) program],
        }),
    askChoices: hostChoices ? null : askChoices ?? FakeHost().call,
    popoutWindows: popoutWindows,
    accountsHost: accountsHost,
    rolesHost: rolesHost,
    agentMoves: agentMoves,
    served: served,
    connectEndpoint: connectEndpoint,
    layout: layout,
    probe: probe,
    openRemote: openRemote,
    speechCapture: capture,
    voiceOutputs: voiceOutputs,
    pcmPlayer: pcmPlayer,
    mode: mode,
    notifier: notifier,
    ask: ask,
    localHost: localHost,
  );
  await tester.pumpWidget(around == null ? app : around(app));
  await tester.pumpAndSettle();
  return written;
}

/// Draws for a while: long enough for a menu or dialog to open or close, with no wait for stillness, which a working
/// session's spinner never reaches.
Future<void> frames(WidgetTester tester) async {
  for (var i = 0; i < 8; i++) {
    await tester.pump(const Duration(milliseconds: 60));
  }
}

/// Opens a new session's view from the side list.
Future<void> newSession(WidgetTester tester) async {
  final button = find.byTooltip('New session');
  if (button.hitTestable().evaluate().isEmpty) {
    await tester.tap(find.byTooltip('Sessions'));
    await frames(tester);
  }
  await tester.tap(button);
  await frames(tester);
}

/// Switches the new-session view from Chat to Workspace.
Future<void> chooseWorkspace(WidgetTester tester) async {
  await tester.tap(find.descendant(of: find.byKey(const Key('new-session-kind')), matching: find.text('Workspace')));
  await frames(tester);
}

Future<void> chooseSource(WidgetTester tester, String label) async {
  await tester.tap(find.byKey(const Key('new-session-source')));
  await frames(tester);
  // At phone width the agents are a row that scrolls.
  await tester.ensureVisible(find.byKey(Key('source $label')).last);
  await tester.tap(find.byKey(Key('source $label')).last);
  await frames(tester);
  await closePicker(tester);
}

/// Chooses Workspace where the new-session view offers Chat, then opens the folder menu's browse item.
Future<void> openFolder(WidgetTester tester) async {
  if (find.byKey(const Key('new-session-folder')).evaluate().isEmpty) await chooseWorkspace(tester);
  await tester.tap(find.byKey(const Key('new-session-folder')));
  await frames(tester);
  await tester.tap(find.byKey(const Key('new-session-browse')));
  await frames(tester);
}

/// Lets real input and output, and the agent's answers, happen outside the test's clock, then draws.
Future<void> settle(WidgetTester tester, [int ms = 60]) async {
  await tester.runAsync(() => Future<void>.delayed(Duration(milliseconds: ms)));
  await frames(tester);
}

/// Settles until [done], or fails saying [what] after a few seconds.
Future<void> until(WidgetTester tester, bool Function() done, String what) async {
  for (var i = 0; i < 100 && !done(); i++) {
    await settle(tester, 30);
  }
  if (!done()) fail('timed out waiting for $what');
}

/// Opens the composer's + menu and chooses its entry [key].
Future<void> choosePlus(WidgetTester tester, String key) async {
  await tester.tap(find.byKey(const Key('composer-plus')));
  await frames(tester);
  await tester.tap(find.byKey(Key(key)));
  await frames(tester);
}

/// Writes [text] and presses Send.
Future<void> send(WidgetTester tester, String text) async {
  // Sections left stay built, their fields too: the one written in is the one in view.
  await tester.enterText(find.byType(TextField).hitTestable().last, text);
  await tester.pump();
  await tester.tap(find.byTooltip('Send'));
  await settle(tester);
}

/// The items of the picker's model list ('model-choice') or of its efforts ('effort-choice').
Finder choiceItems(String kind) =>
    find.byWidgetPredicate((widget) => widget.key is ValueKey<String> && (widget.key as ValueKey<String>).value.startsWith('$kind='));

/// Opens the model pill's picker, where the models and the efforts are both listed.
Future<void> _openModelMenu(WidgetTester tester) async {
  await tester.tap(find.byKey(const Key('option-model')));
  await frames(tester);
}

/// Picks [label] from the composer's control [key]. The model and effort are one picker: `option-effort` is its efforts, beside the models.
Future<void> pick(WidgetTester tester, String key, String label) async {
  if (key == 'option-effort') {
    await _openModelMenu(tester);
  } else {
    await tester.tap(find.byKey(Key(key)));
    await frames(tester);
  }
  await tester.tap(find.text(label).last);
  await settle(tester);
  await closePicker(tester);
}

/// Closes the model, agent and account picker when a choice left it open (a model stays open for its effort).
Future<void> closePicker(WidgetTester tester) async {
  if (find.byKey(const Key('session-picker')).evaluate().isEmpty) return;
  await tester.sendKeyEvent(LogicalKeyboardKey.escape);
  await frames(tester);
}

/// The labels a control's menu offers, closing it again. For `option-model` the models, for `option-effort` the efforts beside
/// them; a mode's menu without its header or the descriptions under each mode.
Future<List<String>> menuOf(WidgetTester tester, String key) async {
  List<String> firstTexts(Finder items) {
    final out = <String>[];
    for (final item in items.evaluate()) {
      final texts = find.descendant(of: find.byWidget(item.widget), matching: find.byType(Text)).evaluate();
      if (texts.isNotEmpty) out.add((texts.first.widget as Text).data ?? '');
    }
    return out;
  }
  final List<String> labels;
  if (key == 'option-model' || key == 'option-effort') {
    await _openModelMenu(tester);
    final kind = key == 'option-model' ? 'model-choice' : 'effort-choice';
    labels = firstTexts(choiceItems(kind));
  } else {
    await tester.tap(find.byKey(Key(key)));
    await frames(tester);
    final items = find.byWidgetPredicate(
      (widget) => (widget is PopupMenuItem || widget is CheckedPopupMenuItem) && widget.key != const Key('mode-header'),
    );
    labels = firstTexts(items);
  }
  // Escape closes the menu: the app's own Escape (stop the turn) leaves the keys of a menu to it.
  await tester.sendKeyEvent(LogicalKeyboardKey.escape);
  await frames(tester);
  return labels;
}

/// Lets what the app left timed, a snackbar or a ledger write, run out before the test ends.
Future<void> finish(WidgetTester tester) async {
  await tester.pump(const Duration(seconds: 10));
  await tester.pump(const Duration(seconds: 10));
}

/// Closes [session], ending its agent: that takes real input and output, so it runs outside the test's clock, where a plain
/// `await store.close(...)` in a widget test never finishes.
Future<void> closeSession(WidgetTester tester, SessionStore store, ChatSession session) async {
  await tester.runAsync(() => store.close(session));
  await frames(tester);
}
