import 'dart:async';

import 'package:caney/pictures.dart' show PictureLimits, PictureUnfit, picturesAmong;
import 'package:caney/shell.dart' show NoticeKind, ShellNotices;
import 'package:caney/window_files.dart' show FilePasteArea, PickAnswer, PickedFiles, WindowFile, clipboardFiles;
import 'package:coqui_acp_chat_ui/coqui_acp_chat_ui.dart';
import 'package:flutter/foundation.dart' show TargetPlatform, defaultTargetPlatform, kIsWeb, visibleForTesting;
import 'package:flutter/services.dart';
import 'package:material_ui/material_ui.dart';

import '../l10n/app_text.dart';
import '../accounts/account_chooser.dart';
import '../accounts/accounts_controller.dart';
import '../acp/local_agent.dart' show InsideFile;
import '../history/agent_switch.dart' show PortableAgents;
import '../config/canoa_config.dart' show Preset, ResolvedLoadout;
import '../extension/composer_extension.dart';
import '../roles/roles_controller.dart';
import '../session_store.dart';
import '../sources/sources.dart';
import '../store/programs.dart' show ProgramStores;
import '../workspace/remote_host.dart' show HostChoice;
import 'agent_events.dart' show AgentCommandInfo, MessageRole;
import 'attachments.dart';
import '../voice/reply_reader.dart';
import '../voice/reply_speaker.dart';
import 'context_pill.dart';
import 'dictation.dart';
import 'palette.dart' show dictationKeys;
import 'reply_voice.dart';
import 'composer_controls.dart';
import 'source_trouble.dart';
import '../usage/usage_warn.dart';
import 'mentions.dart';
import 'session_options.dart';
import 'session_views.dart' show appName;

/// What the composer says while a permission card waits: a message answers nothing and goes once the turn has ended.
const String waitingHint = 'Message for after this turn \u00b7 a request waits';

/// [waitingHint] as it reads on a phone, where the placeholder is one line.
const String narrowWaitingHint = 'Message for after this turn';

/// What the composer offers beyond the session itself, from the app: where an agent can come from, folders, files and the
/// clipboard, and the overlays a session can start with.
final class ComposerKit {
  const ComposerKit({
    this.sources = const [],
    this.checks = const {},
    this.recentFolders = const [],
    this.inGitRepository,
    this.pickFolder,
    this.scratchFolder,
    this.pickFiles,
    this.statFile,
    this.uploadFile,
    this.hostFiles,
    this.listFolder,
    this.resolveInside,
    this.foldersReadable,
    this.remoteFolders,
    this.foldersChanged,
    this.clipboard = const TextClipboard(),
    this.overlays = const [],
    this.defaultOverlays,
    this.loadouts = const {},
    this.defaultLoadout,
    this.onLoadout,
    this.presets = const {},
    this.savePreset,
    this.onSetup,
    this.onProfiles,
    this.pasteAsFile = Composer.defaultPasteAsFile,
    this.enterSteers = false,
    this.onSourceSettings,
    this.onSettings,
    this.onProfile,
    this.onDelegate,
    this.accounts,
    this.roles,
    this.accountsOf,
    this.onAccountSettings,
    this.switchAccount,
    this.switchAgent,
    this.onCompact,
    this.onDetails,
    this.portable,
    this.programs,
    this.extension,
    this.dictation,
    this.reader,
    this.onVoiceMode,
    this.hosts = const [],
    this.chooseHost,
    this.addHost,
    this.manageHosts,
    this.browseFolder,
    this.nativeFolder,
    this.sourcesOf,
    this.recentFoldersOf,
    this.repositoryOf,
    this.pathUnchecked,
  });

  /// Where a new session can start: this app's own host first, then each saved connection. Empty where there is a choice of none,
  /// which hides the host chip.
  final List<HostChoice> hosts;

  /// Aims [session], a draft, at the saved connection [name], or at this app's own host for null; the agents, accounts and recent
  /// folders it offers then come from that host.
  final void Function(ChatSession session, String? name)? chooseHost;

  /// Opens Add connection, and Hosts; each returns to the same draft.
  final Future<void> Function()? addHost;
  final VoidCallback? manageHosts;

  /// Asks which folder [session] works in through its host's own folder listing; null where [pickFolder] is all there is.
  final Future<String?> Function(BuildContext context, ChatSession session)? browseFolder;

  /// This computer's own folder dialog from the window of [context], a shortcut for a draft on Local; null where there is none.
  final Future<String?> Function(BuildContext context)? nativeFolder;

  /// The sources [session] can start from, which are its host's; [sources] when null.
  final List<AgentSource> Function(ChatSession session)? sourcesOf;

  /// The folders sessions worked in on [session]'s host, newest first; [recentFolders] when null.
  final List<String> Function(ChatSession session)? recentFoldersOf;

  /// Whether [session]'s folder is in a git repository on its host, when that is not the host [inGitRepository] asks.
  final bool? Function(ChatSession session)? repositoryOf;

  /// Whether a path [session] is given is taken as typed, with nothing on its host to check it against (a direct ACP endpoint).
  final bool Function(ChatSession session)? pathUnchecked;

  List<AgentSource> _sourcesFor(ChatSession session) => sourcesOf?.call(session) ?? sources;

  List<AgentSource> sourcesFor(ChatSession session) => [
    for (final source in _sourcesFor(session)) if (sourceInstalled(source, checks)) source,
  ];

  bool sourceMissing(ChatSession session, AgentSource source) =>
      !sourceInstalled(_sourcesFor(session).where((each) => each == source).firstOrNull ?? source, checks);

  List<String> recentFor(ChatSession session) => recentFoldersOf?.call(session) ?? recentFolders;

  /// Dictation into the message; null where this build has no way to record, which leaves the microphone out.
  final Dictation? dictation;

  /// Reads replies aloud; null where this build has no voice to read with, which leaves voice mode's switch and the play buttons out.
  final ReplyReader? reader;

  /// Told when voice mode is turned on or off in the composer, to keep the choice.
  final ValueChanged<bool>? onVoiceMode;

  /// Whether Enter steers rather than queues while a turn runs (`[sessions] while_working`); Alt+Enter does the other.
  final bool enterSteers;

  /// What the extension adds above the message and to `+`; null outside it.
  final ComposerExtension? extension;

  /// The overlays a new session starts with: Loadout's defaults, which are `overlays` when null.
  final List<String>? defaultOverlays;

  /// canoa.cfg's loadouts as a session would start with each, by name; a session picks one in the composer.
  final Map<String, ResolvedLoadout> loadouts;

  /// The loadout a session that picks none starts with (`[defaults] loadout`); null when none is set.
  final String? defaultLoadout;

  /// Opens the Store, where an overlay is installed and turned on or off by default; null where there is none.
  final VoidCallback? onLoadout;

  /// canoa.cfg's `[profiles]` by name: the values a new session may start with, chosen in its footer.
  final Map<String, Preset> presets;

  /// Writes the profile [name] into canoa.cfg as [preset], a new one or one that is changed; false when it could not be written.
  /// Null where canoa.cfg is not the person's to write, which offers no saving.
  final Future<bool> Function(String name, Preset preset)? savePreset;

  /// Shows the setup [session] starts with, layer by layer; null where it cannot be worked out.
  final void Function(ChatSession session)? onSetup;

  /// Opens Settings at the profiles; null where there is none.
  final VoidCallback? onProfiles;

  /// The sources Settings has, in its order.
  final List<AgentSource> sources;

  /// What each source needs and whether it is here, once checked.
  final Map<AgentSource, SourceCheck> checks;

  /// Folders sessions worked in, most recent first.
  final List<String> recentFolders;
  final bool Function(String folder)? inGitRepository;
  final Future<String?> Function(BuildContext context)? pickFolder;

  /// The folder a draft with none chosen works in; null where there is none.
  final String? Function(ChatSession session)? scratchFolder;

  /// Asks the person for files from the window of `context`, what was clicked: caney's `pickFiles`, or a test's.
  final Future<PickAnswer> Function(BuildContext context)? pickFiles;

  /// A file's size in bytes, or null where it cannot be read.
  final Future<int?> Function(String path)? statFile;

  /// Keeps a picked file on the computer the agent runs on and says where, for a page that has no path to give: anything but a
  /// small image then goes as that file, where it would otherwise have to be text embedded in the message. Null where a picked
  /// file is read as it is.
  final Future<({String path, int size})> Function(String name, List<int> bytes)? uploadFile;

  /// Whether [pickFolder] and [uploadFile] reach the computer [session]'s agent runs on: false for a session on another peer, whose
  /// agent could not read a folder or file of this page's host. Null means they do for every session.
  final bool Function(ChatSession session)? hostFiles;

  /// The clipboard's text, for the Paste button and for a paste key that reaches the field. The files and pictures on it are
  /// caney's: its [FilePasteArea] takes a paste key's and `clipboardFiles` reads the button's, in whichever window the composer
  /// is drawn.
  final ClipboardReader clipboard;

  /// The files and folders under a folder on this computer, as paths relative to it, and the file or folder one names when it is
  /// inside the folder: what an `@` offers. Null where files cannot be read by their path.
  final Future<List<String>> Function(String folder)? listFolder;
  final Future<InsideFile?> Function(String folder, String relative)? resolveInside;

  /// Whether [session]'s folder is on a computer this app reads folders of (for `@` names); null means this one, for a session
  /// started here.
  final bool Function(ChatSession session)? foldersReadable;

  /// The folder services of the host [session] runs on when that is another Canoa host, for its @ names: that host lists its own
  /// folders, and this computer's are not read. Null for a session on no other host.
  final FolderServices? Function(ChatSession session)? remoteFolders;

  /// Told when a folder's answer arrives that a widget built with a guess.
  final Listenable? foldersChanged;

  /// canoa.cfg's overlays, by name, in their order.
  final List<String> overlays;
  final int pasteAsFile;


  /// Opens Settings at its sources.
  final VoidCallback? onSourceSettings;

  /// Opens Settings.
  final VoidCallback? onSettings;

  /// The programs the host's Store keeps, when it grants installing them: where a source whose program is missing is put right.
  final ProgramStores? programs;

  /// The accounts the host knows, for the chip that names the one a session runs on; null where the app has none.
  final AccountsController? accounts;

  /// The host's roles, for the Role control of a new session and of the picker; null where the app has none.
  final RolesController? roles;

  /// The accounts of the saved connection a session was aimed at, null while that host has told none; used instead of [accounts]
  /// for a session that has a host.
  final AccountsController? Function(ChatSession session)? accountsOf;

  /// The accounts the chip and picker list for [session] (any session when null): its own host's when it is aimed at one.
  AccountsController? accountsFor(ChatSession? session) => session?.host == null ? accounts : accountsOf?.call(session!);

  /// Opens Settings at Accounts.
  final VoidCallback? onAccountSettings;

  /// Moves a running session to another account, ending its agent and starting one on that account that opens the same
  /// conversation; answers whether it moved. Null where the app cannot start agents.
  final Future<bool> Function(ChatSession session, String account)? switchAccount;

  /// Sends the compact command [session]'s agent reports; offered only when it reports one.
  final void Function(ChatSession session)? onCompact;

  /// Opens the Details inspector for [session].
  final void Function(ChatSession session)? onDetails;

  /// Moves a running session to another agent of this computer: the host exports the conversation and imports it into that agent,
  /// which opens it; answers whether it moved. Null where the app cannot do that.
  final Future<bool> Function(ChatSession session, AgentSource source)? switchAgent;

  /// What each of the host's sources can export and import, which says which agents a running conversation can go to.
  final PortableAgents? portable;

  /// Shows what a session was given of its profile.
  final void Function(ChatSession session)? onProfile;

  /// Opens the dialog in which the person hands a task to another agent; null where the app has none.
  final void Function(ChatSession session)? onDelegate;
}

/// The long edge a picture added from a file is scaled to at most, and one pasted from the clipboard, which is mostly a
/// screenshot with words to be read in it.
const _fileEdge = 2048, _pastedEdge = 8192;

/// What a pasted picture is opened within: a screenshot comes as a bitmap, four bytes a pixel, far larger than a file of the
/// same picture.
const _pastedLimits = PictureLimits(maxBytes: 201 * 1024 * 1024);

/// Words why the picture [name] could not be added.
typedef PictureRefusal = String Function(String name, PictureUnfit why);

/// The [PictureRefusal] of [context]'s language, taken now: the picture is fitted after the screen may be gone.
PictureRefusal pictureRefusal(BuildContext context) {
  final words = {for (final why in PictureUnfit.values) why: why.message(context)};
  return (name, why) => '$name: ${words[why]}.';
}

/// Adds the files at [paths] to [session]: an image by its bytes, anything else by its path. Answers what went wrong, by file.
Future<List<String>> addPaths(SessionStore store, ChatSession session, List<String> paths, ComposerKit kit,
    {required PictureRefusal unfit, Future<List<int>> Function(String path)? read}) async {
  final problems = <String>[];
  for (final path in paths) {
    final name = path.split(RegExp(r'[\\/]')).where((part) => part.isNotEmpty).lastOrNull ?? path;
    try {
      final size = await kit.statFile?.call(path);
      if (size == null) {
        problems.add('$name cannot be read.');
        continue;
      }
      final String? problem;
      if (imageTypeOf(name, null) != null && size <= maxAttachedImage) {
        problem = await store.addAttachmentFitted(session, name, await (read ?? store.readFile)(path), path: path, unfit: unfit);
      } else {
        problem = store.addFile(session, name, path, size);
      }
      if (problem != null) problems.add(problem);
    } on Object catch (error) {
      problems.add('$name: $error');
    }
  }
  return problems;
}

/// What a session keeps for its next message, as the composer reads and changes it.
final class SessionAttachments implements ComposerAttachments {
  SessionAttachments(this.store, this.session, this.kit, {required this.unfit});

  final SessionStore store;
  final ChatSession session;
  final ComposerKit kit;
  final PictureRefusal unfit;

  @override
  bool get canAttach => store.canAttach(session);

  @override
  List<ComposerChip> get chips => [
    for (final attachment in session.attachments)
      ComposerChip(
        key: attachment,
        name: attachment.name,
        detail: switch (attachment.kind) {
          AttachmentKind.folder => 'Folder',
          AttachmentKind.resource => 'Resource',
          _ => sizeLabel(attachment.size),
        },
        kind: switch (attachment.kind) {
          AttachmentKind.image => ChipKind.image,
          AttachmentKind.text => ChipKind.text,
          AttachmentKind.file || AttachmentKind.resource => ChipKind.file,
          AttachmentKind.folder => ChipKind.folder,
        },
        thumbnail: attachment.isImage ? attachment.bytes : null,
        note: store.refusalOf(session, attachment) ?? store.routeNote(session, attachment),
        refused: store.refusalOf(session, attachment) != null,
      ),
  ];

  @override
  Future<List<String>> addFiles(List<PickedFile> files) => _addFiles(files, _fileEdge);

  Future<List<String>> _addFiles(List<PickedFile> files, int maxEdge) async {
    final problems = <String>[];
    for (final file in files) {
      if (file.path.isNotEmpty && kit.statFile != null) {
        problems.addAll(await addPaths([file.path]));
      } else {
        try {
          final bytes = await file.read();
          final upload = kit.hostFiles?.call(session) == false ? null : kit.uploadFile;
          final String? problem;
          if (upload != null && !(imageTypeOf(file.name, file.mimeType) != null && bytes.length <= maxAttachedImage)) {
            if (bytes.isEmpty) {
              problem = '${file.name} is empty.';
            } else {
              final kept = await upload(file.name, bytes);
              problem = store.addFile(session, file.name, kept.path, kept.size, mimeType: file.mimeType);
            }
          } else {
            problem = await store.addAttachmentFitted(session, file.name, bytes, mimeType: file.mimeType, maxEdge: maxEdge, unfit: unfit);
          }
          if (problem != null) problems.add(problem);
        } on Object catch (error) {
          problems.add('${file.name}: $error');
        }
      }
    }
    return problems;
  }

  @override
  Future<List<String>> addPaths(List<String> paths) => _addPaths(store, session, paths, kit, unfit: unfit);

  /// What a drop or a paste key gave ([pasted] says which). On a desktop a file or folder comes with its path and is added by
  /// it, with the checks a path has; a picture with no path is one from the clipboard. A browser's files are read when sent
  /// ([addFiles]), with an unnamed clipboard picture given the next pasted-image name so pasting more than one keeps each.
  Future<List<String>> addGiven(List<WindowFile> files, {bool desktop = !kIsWeb, bool pasted = false}) async {
    if (!desktop) {
      final problems = <String>[];
      for (final file in files) {
        final picked = pickedFile(file);
        final renamed = pasted && _isUnnamedPicture(file)
            ? (name: _pastedName(), path: picked.path, mimeType: picked.mimeType, read: picked.read)
            : picked;
        problems.addAll(await _addFiles([renamed], pasted ? _pastedEdge : _fileEdge));
      }
      return problems;
    }
    final problems = await addPaths([
      for (final file in files)
        if (file.path case final path? when path.isNotEmpty) path,
    ]);
    for (final file in files) {
      if (file.path?.isNotEmpty ?? false) continue;
      try {
        // Told by its first bytes: a clipboard's picture need not say what it is.
        final found = await picturesAmong([file], limits: _pastedLimits);
        if (found.pictures.firstOrNull case final picture?) {
          final problem = await _addPasted(picture.bytes);
          if (problem != null) problems.add(problem);
        } else if (found.others.first.why == PictureUnfit.tooLargeToOpen) {
          problems.add(unfit(file.name, PictureUnfit.tooLargeToOpen));
        } else {
          problems.addAll(await addFiles([pickedFile(file)]));
        }
      } on Object catch (error) {
        problems.add('${file.name}: $error');
      }
    }
    return problems;
  }

  /// Whether a browser's pasted [file] is an unnamed clipboard picture (empty name or the browser's `image.<ext>`), rather than
  /// a named file copied from a folder.
  static bool _isUnnamedPicture(WindowFile file) =>
      imageTypeOf(file.name, file.mimeType) != null && (file.name.isEmpty || _browserPictureName.hasMatch(file.name));

  static final _browserPictureName = RegExp(r'^image\.[a-z0-9]+$', caseSensitive: false);

  /// The next free name of a pasted picture, whatever its ending.
  String _pastedName() {
    var n = 1;
    while (session.attachments.any((item) => item.name.startsWith('Pasted image $n.'))) {
      n++;
    }
    return 'Pasted image $n.png';
  }

  Future<String?> _addPasted(Uint8List bytes) =>
      store.addAttachmentFitted(session, _pastedName(), bytes, mimeType: 'image/png', maxEdge: _pastedEdge, limits: _pastedLimits, unfit: unfit);

  /// The package's own way in for a clipboard that answers a picture. The app's answers none: what it finds goes to [addGiven].
  @override
  String? addImage(Uint8List bytes) => store.addAttachment(session, _pastedName(), bytes, mimeType: 'image/png');

  @override
  String? addText(String text) => store.addText(session, text);

  @override
  String? addFolder(String path) {
    final name = path.split(RegExp(r'[\\/]')).where((part) => part.isNotEmpty).lastOrNull ?? path;
    return store.addFolder(session, name, path);
  }

  @override
  void remove(Object key) => store.removeAttachment(session, key as Attachment);
}

final _addPaths = addPaths;

/// What the [Composer] reads for its Paste button and for a paste key that reaches the field.
///
/// The button's click asks caney for the files and the picture on the clipboard ([clipboardFiles], called before any await: a
/// browser gives the clipboard only to the call the click made) and hands them to [give], beside text as the button always took
/// them. What was given is not pasted again as text. A paste key never gets here with files: the [FilePasteArea] around the box
/// heard it first and took them, or left them with the text, so a key reads only the text.
final class _BoxClipboard implements ClipboardReader {
  _BoxClipboard({required this.context, required this.words, required this.give});

  final BuildContext context;

  /// The clipboard's text, as the kit has it.
  final ClipboardReader words;

  /// Takes the files and pictures the click found.
  final Future<void> Function(List<WindowFile> files) give;

  bool _gave = false;
  bool _taken = false;

  /// The [FilePasteArea] took files for a paste key. Where it held the key until the clipboard answered it hands the key to the
  /// field in the same turn, by when the person may have let go of V: until the turn ends, a read is that key's.
  void takenByKey() {
    _taken = true;
    scheduleMicrotask(() => _taken = false);
  }

  @override
  Future<Uint8List?> image() async {
    _gave = false;
    if (_taken || HardwareKeyboard.instance.isLogicalKeyPressed(LogicalKeyboardKey.keyV)) return null;
    final files = await clipboardFiles(context, alsoWithText: true);
    if (files.isEmpty) return null;
    _gave = true;
    await give(files);
    return null;
  }

  @override
  Future<List<String>> files() async => const [];

  @override
  Future<String?> text() async => _gave ? null : words.text();
}

/// [file], dropped, pasted or picked, as the composer takes it: a browser's has no path, and is read when sent.
PickedFile pickedFile(WindowFile file) =>
    (name: file.name, path: file.path ?? '', mimeType: file.mimeType, read: file.readAsBytes);

/// The message being written, in one box: `+` at the left, the text, what goes with it as cards above it, and at the right the
/// microphone while it is empty and Send once it is not. Under the box a quiet line holds the model and effort, the mode, the
/// account and, for a draft, the source and the rest of what it starts with. The package's [Composer] draws it; what is Canoa's
/// (the controls, the session's attachments, the extension's header) goes in its slots.
class SessionComposer extends StatefulWidget {
  const SessionComposer({
    super.key,
    required this.store,
    required this.session,
    required this.controller,
    required this.kit,
    required this.onSend,
    this.focusNode,
    this.enabled = true,
    this.working = false,
    this.onStop,
    this.onSteer,
    this.commands = const [],
    this.centred = false,
    this.assistant = false,
    this.simple = false,
    this.speaker,
    @visibleForTesting this.desktop = !kIsWeb,
  });

  /// Whether it is a desktop's, where a file comes with its path and is added by it. A test says otherwise for a browser.
  final bool desktop;

  /// What reads replies aloud for this composer's conversation, in place of the kit's reader: a window of its own has voice mode of
  /// its own conversation. It keeps its own choice, so the kit's [ComposerKit.onVoiceMode] is not told.
  final ReplySpeaker? speaker;

  /// Whether it is the chat-only app's: under the box only the source and the model, already set, which a draft may change; no
  /// effort, mode, account, folder or other controls. Anything more is the whole app's.
  final bool simple;

  /// Whether it is the assistant's: under the box only its source and model, as its preset set them, and nothing to choose (no
  /// effort, mode, account, folder or other controls).
  final bool assistant;

  final SessionStore store;
  final ChatSession session;
  final TextEditingController controller;
  final FocusNode? focusNode;
  final ComposerKit kit;
  final bool enabled;
  final VoidCallback onSend;
  final bool working;
  final VoidCallback? onStop;

  /// Gives the message to the agent now, while its turn runs; null offers no Steer.
  final VoidCallback? onSteer;
  final List<AgentCommandInfo> commands;

  /// Whether it is the middle of a new session's empty view rather than docked under a conversation.
  final bool centred;

  @override
  State<SessionComposer> createState() => _SessionComposerState();
}

class _SessionComposerState extends State<SessionComposer> {
  FocusNode? _ownedFocus;
  FocusNode? _boundFocus;
  FocusOnKeyEventCallback? _priorOnKeyEvent;

  FocusNode get _webFocus => widget.focusNode ?? (_ownedFocus ??= FocusNode(debugLabel: 'SessionComposer'));

  @override
  void initState() {
    super.initState();
    _bindFocus();
  }

  @override
  void didUpdateWidget(SessionComposer oldWidget) {
    super.didUpdateWidget(oldWidget);
    _bindFocus();
    if ((widget.desktop || widget.focusNode != null) && _ownedFocus != null) {
      _ownedFocus!.dispose();
      _ownedFocus = null;
    }
  }

  @override
  void dispose() {
    _unbindFocus();
    _ownedFocus?.dispose();
    super.dispose();
  }

  void _bindFocus() {
    final target = widget.desktop ? null : _webFocus;
    if (identical(target, _boundFocus)) return;
    _unbindFocus();
    if (target == null) return;
    _boundFocus = target;
    _priorOnKeyEvent = target.onKeyEvent;
    target.onKeyEvent = _onWebKey;
  }

  void _unbindFocus() {
    final bound = _boundFocus;
    if (bound == null) return;
    if (identical(bound.onKeyEvent, _onWebKey)) bound.onKeyEvent = _priorOnKeyEvent;
    _boundFocus = null;
    _priorOnKeyEvent = null;
  }

  // In a browser, leave Ctrl+V (Cmd+V on Apple) to the browser so it fires its own `paste` event: caney's FilePasteArea takes
  // pasted pictures and files from that event, and the browser pastes text into the field without asking for clipboard permission.
  // Handling the key in Composer calls preventDefault on keydown and stops the browser from firing `paste`.
  KeyEventResult _onWebKey(FocusNode node, KeyEvent event) {
    if (widget.enabled && (event is KeyDownEvent || event is KeyRepeatEvent) && event.logicalKey == LogicalKeyboardKey.keyV) {
      final keys = HardwareKeyboard.instance;
      final mac = defaultTargetPlatform == TargetPlatform.macOS || defaultTargetPlatform == TargetPlatform.iOS;
      if ((mac ? keys.isMetaPressed : keys.isControlPressed) && !keys.isAltPressed && !keys.isShiftPressed) {
        return KeyEventResult.skipRemainingHandlers;
      }
    }
    return _priorOnKeyEvent?.call(node, event) ?? KeyEventResult.ignored;
  }

  @override
  Widget build(BuildContext context) => LayoutBuilder(
    builder: (context, box) => Actions(
      actions: _fieldOwnsVerticalMoves,
      // A dictation that is under way keeps its microphone in view, though text has been typed beside it.
      child: ListenableBuilder(
        listenable: widget.kit.dictation ?? _nothing,
        // A file or picture pasted comes to the area: in a browser as the paste itself, on a desktop through the paste key, which
        // caney hears before the field in the window the composer is drawn in. What was copied with text (cells with a picture of
        // themselves, a file with its name) comes with the text, which the field takes as its own paste: the Paste button has
        // always taken the picture beside text, and a paste key does not give it up.
        builder: (context, _) {
          final clipboard = _BoxClipboard(context: context, words: widget.kit.clipboard, give: (files) => _pasted(context, files));
          return FilePasteArea(
            enabled: widget.store.canAttach(widget.session),
            alsoWithText: true,
            onFiles: (files) {
              clipboard.takenByKey();
              unawaited(_pasted(context, files));
            },
            child: _composer(context, clipboard, narrow: box.maxWidth < Composer.wideFrom),
          );
        },
      ),
    ),
  );

  static final Listenable _nothing = Listenable.merge(const []);

  Future<void> _pasted(BuildContext context, List<WindowFile> files) async {
    final notices = ShellNotices.maybeOf(context);
    final problems = await SessionAttachments(widget.store, widget.session, widget.kit, unfit: pictureRefusal(context))
        .addGiven(files, desktop: widget.desktop, pasted: true);
    if (problems.isNotEmpty) notices?.show(problems.join('\n'), kind: NoticeKind.error);
  }

  /// Up and Down, and Page Up and Page Down, in the field are the field's: the selection area around the screen has actions for
  /// the same intents, and a field that defers to it can be handed an action that is not its own. Each is answered by handing the
  /// intent back to the field's default, which for both is one action typed by their common [DirectionalCaretMovementIntent].
  static final Map<Type, Action<Intent>> _fieldOwnsVerticalMoves = {
    ExtendSelectionVerticallyToAdjacentLineIntent: _FieldMove<DirectionalCaretMovementIntent>(),
    ExtendSelectionVerticallyToAdjacentPageIntent: _FieldMove<DirectionalCaretMovementIntent>(),
  };

  /// [narrow] is a phone's width, where the placeholder is one line and so takes its short forms.
  Widget _composer(BuildContext context, ClipboardReader clipboard, {required bool narrow}) {
    final store = widget.store;
    final session = widget.session;
    final controller = widget.controller;
    final focusNode = widget.desktop ? widget.focusNode : _webFocus;
    final kit = widget.kit;
    final enabled = widget.enabled;
    final onSend = widget.onSend;
    final working = widget.working;
    final onStop = widget.onStop;
    final onSteer = widget.onSteer;
    final commands = widget.commands;
    final centred = widget.centred;
    final assistant = widget.assistant;
    final simple = widget.simple;
    final speaker = widget.speaker;
    final draft = session.status == SessionStatus.draft;
    // The chat alone leaves the mode to the preset, save in the browser's extension, where the person reads and changes it.
    final modeShown = simple && kit.extension is TabsComposerExtension;
    final source = session.source;
    final missingSource = source != null && kit.sourceMissing(session, source);
    final options = store.optionsOf(session);
    final seen = store.optionsSeen(session);
    final remote = kit.remoteFolders?.call(session);
    final inFolder = session.cwd?.isNotEmpty ?? false
        ? remote != null
              ? SessionMentions(store: store, session: session, list: remote.list, resolve: remote.resolve, scope: session.host ?? '')
              : kit.listFolder != null && kit.resolveInside != null && SessionMentions.offeredFor(session, readable: kit.foldersReadable)
              ? SessionMentions(store: store, session: session, list: kit.listFolder!, resolve: kit.resolveInside!)
              : null
        : null;
    // An `@` also names MCP resources, subagents, and the other conversations; only a session that can take attachments has any.
    final atMentions = store.canAttach(session) ? SessionAtMentions(store: store, session: session, files: inFolder) : null;
    final hasAnyAt = atMentions != null &&
        (inFolder != null ||
            atMentions.conversationsFor('').isNotEmpty ||
            atMentions.resourcesFor('').isNotEmpty ||
            atMentions.subagentsFor('').isNotEmpty);
    final mentions = hasAnyAt ? atMentions : null;
    final actions = _actions(session);
    final dictation = kit.dictation;
    final voice = speaker ?? kit.reader;
    final voiceChanged = speaker != null ? (_) {} : kit.onVoiceMode ?? (_) {};
    final waiting = session.pendingPermissions.isNotEmpty && working;
    return Composer(
      controller: controller,
      focusNode: focusNode,
      onSend: onSend,
      enabled: enabled,
      working: working,
      starting: store.isStarting(session),
      onStop: onStop,
      onSteer: onSteer,
      // While a request waits Enter answers nothing, whatever it does otherwise: declining is a press of its own.
      enterSteers: kit.enterSteers && !waiting,
      queueTooltip: waiting ? context.t('composer.queue_waiting') : null,
      steerTooltip: waiting ? context.t('composer.steer_waiting') : null,
      commands: commands,
      actions: actions,
      actionsTitle: '$appName actions',
      // / lists everything the session has, scrolling past what fits.
      suggestionLimit: 200,
      mentions: mentions,
      centred: centred,
      hint: _hint(narrow: narrow),
      header: kit.extension?.header(context, session, controller),
      attachments: SessionAttachments(store, session, kit, unfit: pictureRefusal(context)),
      pickFiles: kit.pickFiles == null
          ? null
          : () async => switch (await kit.pickFiles!(context)) {
              PickedFiles(:final files) => [for (final file in files) pickedFile(file)],
              _ => const <PickedFile>[],
            },
      pickFolder: simple || kit.hostFiles?.call(session) == false || kit.pickFolder == null ? null : () => kit.pickFolder!(context),
      clipboard: clipboard,
      pasteAsFile: kit.pasteAsFile,
      plusItems: [
        ...?kit.extension?.menuItems(context, session),
        if (mentions != null)
          MenuItemButton(
            key: const Key('plus-mention'),
            leadingIcon: const Icon(Icons.alternate_email, size: 18),
            // A mention is read at the start of a word, so the entry adds one to the end.
            onPressed: () {
              final text = controller.text;
              final at = text.isEmpty || RegExp(r'\s$').hasMatch(text) ? '@' : ' @';
              controller.value = TextEditingValue(text: '$text$at', selection: TextSelection.collapsed(offset: text.length + at.length));
              focusNode?.requestFocus();
            },
            child: Text(inFolder != null ? context.t('composer.mention_file') : 'Mention a conversation'),
          ),
        MenuItemButton(
          key: const Key('plus-slash'),
          leadingIcon: const Icon(Icons.terminal, size: 18),
          // Commands are read from the start of the message, so the entry is there for an empty one.
          onPressed: controller.text.isEmpty
              ? () {
                  controller.value = const TextEditingValue(text: '/', selection: TextSelection.collapsed(offset: 1));
                  focusNode?.requestFocus();
                }
              : null,
          child: Text(context.t('composer.slash_commands')),
        ),
        // The microphone gives way to Send once something is typed, so dictating into a message goes on from here (or the shortcut).
        if (dictation != null)
          MenuItemButton(
            key: const Key('plus-dictate'),
            leadingIcon: const Icon(Icons.mic_none, size: 18),
            onPressed: dictation.cancellable ? null : () => unawaited(dictation.start()),
            child: Text(context.t('composer.dictate', {'keys': dictationKeys})),
          ),
        if (voice case final reader? when reader.available) VoiceModeMenuItem(reader: reader, onChanged: voiceChanged),
      ],
      onShiftTab: assistant || (simple && !modeShown) || session.status == SessionStatus.preview ? null : () => unawaited(store.cycleMode(session)),
      recall: _lastSent,
      primary: dictation == null ? null : DictationButton(dictation: dictation, controller: controller, shortcut: dictationKeys),
      holdPrimary: dictation != null && dictation.state != DictationState.idle,
      // Quiet text under the box, the choices a person changes most first; a draft's extra choosers follow in the same line.
      below: assistant
          ? [
              AssistantSourcePill(session: session),
              ModelEffortChooser(store: store, session: session, options: options, kit: kit, seen: seen, modelOnly: true),
              if (working) const _Busy(),
            ]
          : simple
          ? [
              // A draft's source and model are chosen from the picker; once the agent runs they are only read.
              if (draft || missingSource) SourceChooser(store: store, session: session, kit: kit, simple: true) else AssistantSourcePill(session: session),
              ModelEffortChooser(store: store, session: session, options: options, kit: kit, seen: seen, modelOnly: !draft, showEffort: false),
              // The extension's narrow panel says the mode too, which decides what asks the person.
              if (modeShown) ModeChooser(store: store, session: session, options: options, seen: seen),
              if (working) const _Busy(),
            ]
          : [
        ModelEffortChooser(store: store, session: session, options: options, kit: kit, seen: seen),
        ModeChooser(store: store, session: session, options: options, seen: seen),
        AccountChooser(store: store, session: session, kit: kit),
        if (draft || missingSource) SourceChooser(store: store, session: session, kit: kit),
        if (draft) SourceTroubleChip(store: store, session: session, kit: kit),
        if (draft && session.kind == SessionKind.workspace) PlaceToggle(store: store, session: session, kit: kit),
        if (draft && (kit.presets.isNotEmpty || kit.savePreset != null)) PresetChooser(store: store, session: session, kit: kit),
        if (options.any((option) => roleOf(option) == OptionRole.other)) MoreChooser(store: store, session: session, options: options),
        if (draft) CacheChooser(store: store, session: session),
        if (kit.overlays.isNotEmpty || kit.loadouts.isNotEmpty || session.profile != null) OverlaysChooser(store: store, session: session, kit: kit),
        if (session.status != SessionStatus.preview && session.reportsUsage)
          UsagePill(report: session.usageReport, warnPermille: UsageWarn.of(context)),
        if (!draft)
          ContextComposerPill(
            usage: session.usage,
            onCompact: !working &&
                    compactPrompt(session) != null &&
                    kit.onCompact != null
                ? () => kit.onCompact!(session)
                : null,
            onOpenDetails: kit.onDetails == null ? null : () => kit.onDetails!(session),
          ),
        if (voice case final reader? when reader.available)
          VoiceModeStatus(reader: reader, controller: controller, dictation: kit.dictation, onChanged: voiceChanged),
        if (working) const _Busy(),
      ],
    );
  }

  /// What the message field says while it is empty: who it goes to and the keys that send it.
  String _hint({required bool narrow}) {
    if (!widget.enabled) return widget.store.isStarting(widget.session) ? 'Starting ${widget.session.agent}…' : 'Connect to a host to chat';
    if (widget.session.pendingPermissions.isNotEmpty) return narrow ? narrowWaitingHint : waitingHint;
    final name = widget.session.isDraft ? (widget.session.source?.displayName ?? 'an agent') : (shortLine(widget.session.agent) ?? 'the agent');
    if (narrow) return 'Message $name';
    final keys = !widget.working
        ? 'Enter to send'
        : widget.onSteer == null
        ? 'Enter to queue'
        : widget.kit.enterSteers
        ? 'Enter to steer, Alt+Enter to queue'
        : 'Enter to queue, Alt+Enter to steer';
    return 'Message $name \u00b7 $keys';
  }

  /// Canoa's own entries in the `/` list: what the person could do from the controls, by name.
  List<ComposerAction> _actions(ChatSession session) => widget.assistant || widget.simple ? _givenActions(session) : [
    ..._givenActions(session),
    if (session.status != SessionStatus.preview)
      ComposerAction(name: 'mode', description: 'Switch to the next mode', run: () => unawaited(widget.store.cycleMode(session))),
    if (widget.kit.onSettings != null) ComposerAction(name: 'settings', description: 'Open Settings', run: widget.kit.onSettings!),
    if (widget.kit.onSourceSettings != null) ComposerAction(name: 'sources', description: 'Open the source settings', run: widget.kit.onSourceSettings!),
    if (widget.kit.onLoadout != null) ComposerAction(name: 'loadout', description: 'Open Loadouts', run: widget.kit.onLoadout!),
    if (widget.kit.onDelegate != null && widget.store.canDelegate(session))
      ComposerAction(name: 'delegate', description: 'Hand a task to another agent', run: () => widget.kit.onDelegate!(session)),
    if (widget.kit.onProfile != null && session.profile != null)
      ComposerAction(name: 'profile', description: 'Show what this session was given', run: () => widget.kit.onProfile!(session)),
  ];

  /// The skills, MCP servers, and attached MCP server tools given to [session]. A pick writes a request for the agent to finish
  /// and send. A skill the agent lists under its own commands is not listed twice.
  List<ComposerAction> _givenActions(ChatSession session) {
    final given = session.profile?.applied;
    final mcpTools = session.mcpInventory?.tools ?? const <McpTool>[];
    if (given == null && mcpTools.isEmpty) return const [];
    final listed = {
      for (final command in widget.commands) ...[command.name, command.name.substring(command.name.lastIndexOf(':') + 1)],
    };
    ComposerAction offer(String name, String group, String description, String request) => ComposerAction(
      name: name,
      description: description,
      group: group,
      run: () {
        widget.controller.value = TextEditingValue(text: request, selection: TextSelection.collapsed(offset: request.length));
        (_boundFocus ?? widget.focusNode)?.requestFocus();
      },
    );
    final byServer = <String, List<McpTool>>{};
    for (final tool in mcpTools) {
      byServer.putIfAbsent(tool.server, () => []).add(tool);
    }
    return [
      if (given != null) ...[
        for (final item in given)
          if (item.key.startsWith('skills.') && !listed.contains(item.key.substring('skills.'.length)))
            offer(item.key.substring('skills.'.length), 'Skills given to this session', 'Ask the agent to use this skill',
                'Use the ${item.key.substring('skills.'.length)} skill to '),
        for (final item in given)
          if (item.key.startsWith('mcp.') && !item.key.substring('mcp.'.length).contains('.'))
            offer(item.key.substring('mcp.'.length), 'MCP servers given to this session', 'Ask the agent to use this server\'s tools',
                'Use the ${item.key.substring('mcp.'.length)} MCP server to '),
      ],
      for (final entry in byServer.entries)
        for (final tool in entry.value)
          offer(
            tool.name,
            'Tools · ${entry.key}',
            tool.description ?? tool.title ?? 'Ask the agent to run this tool on ${entry.key}',
            'Use the ${tool.name} tool of ${entry.key} to ',
          ),
    ];
  }

  /// The last message the person sent here, which Up in an empty message brings back.
  String? _lastSent() {
    for (final message in widget.session.messages.reversed) {
      if (message.role == MessageRole.user) return message.text;
    }
    return null;
  }
}

/// The field's own action for [T], reached through the overridable action the field asks about.
final class _FieldMove<T extends Intent> extends ContextAction<T> {
  @override
  Object? invoke(T intent, [BuildContext? context]) => callingAction?.invoke(intent);
}

/// A small spinner at the end of the line under the box while a turn runs.
class _Busy extends StatelessWidget {
  const _Busy();

  @override
  Widget build(BuildContext context) => const Padding(
    padding: EdgeInsets.symmetric(horizontal: 8),
    child: SizedBox.square(key: Key('composer-busy'), dimension: 12, child: CircularProgressIndicator(strokeWidth: 1.5)),
  );
}
