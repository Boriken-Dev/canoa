import 'dart:typed_data';

import 'package:caney/caney.dart';
import 'package:material_ui/material_ui.dart';

import '../entry.dart';

const windowEntries = [
  GalleryEntry(
    'window',
    'Window of the app',
    widgets: {'AppWindowsScope'},
    builder: window,
    size: Size(480, 160),
  ),
  GalleryEntry(
    'guard',
    'Ask before it closes',
    widgets: {'CloseGuard'},
    builder: guard,
    size: Size(480, 180),
  ),
  GalleryEntry(
    'files',
    'Files dropped and pasted',
    widgets: {'FileDropArea', 'FilePasteArea'},
    builder: files,
    size: Size(560, 280),
  ),
  GalleryEntry(
    'picture',
    'Picture of a player',
    widgets: {'PictureSurface'},
    builder: picture,
    size: Size(560, 320),
    padded: false,
  ),
  GalleryEntry(
    'remote',
    'Keys and pointer of another computer',
    widgets: {'SystemKeysArea', 'PointerLockArea', 'PointerPictureArea'},
    builder: remote,
    size: Size(560, 260),
  ),
];

//> window
Widget window(BuildContext context) => Center(
  child: FilledButton.icon(
    icon: const Icon(Icons.open_in_new),
    label: const Text('Open a window'),
    onPressed: () {
      final theme = Theme.of(context);
      // WindowsHost.run puts the AppWindowsScope around the app.
      final opened = AppWindows.of(context).open(
        WindowRequest(
          kind: 'note',
          title: 'A window of the gallery',
          size: const Size(480, 320),
          builder: (_) => Theme(
            data: theme,
            child: const Material(
              child: EmptyState(title: 'The same app, in another window'),
            ),
          ),
        ),
      );
      if (opened == null) {
        ShellNotices.maybeOf(context)?.show('It could not be opened here');
      }
    },
  ),
);
//<

//> guard
Widget guard(BuildContext context) => Held(
  () => false,
  builder: (context, unsaved, set) => CloseGuard(
    holds: () => unsaved,
    ask: _mayClose,
    child: SettingsSwitch(
      title: 'There is something to lose',
      description: 'On: closing this window asks first.',
      value: unsaved,
      onChanged: set,
    ),
  ),
);

Future<bool> _mayClose(BuildContext context) async =>
    await showShellDialog<bool>(
      context,
      builder: (context) => ShellDialog(
        title: 'Close without saving?',
        body: const Text('What you wrote is lost.'),
        actions: [
          TextButton(
            onPressed: () => Navigator.of(context).pop(false),
            child: const Text('Stay'),
          ),
          FilledButton(
            onPressed: () => Navigator.of(context).pop(true),
            child: const Text('Close'),
          ),
        ],
      ),
    ) ??
    false;
//<

//> files
Widget files(BuildContext context) => Held(
  () => const <WindowFile>[],
  builder: (context, given, set) => FilePasteArea(
    onFiles: set,
    child: FileDropArea(
      onFiles: set,
      builder: (context, over, child) => DecoratedBox(
        decoration: BoxDecoration(
          borderRadius: BorderRadius.circular(12),
          border: Border.all(
            color: over
                ? LookTokens.of(context).accent
                : LookTokens.of(context).border,
          ),
        ),
        child: child,
      ),
      child: EmptyState(
        icon: Icons.upload_file,
        title: given.isEmpty
            ? 'Drop files here, or paste them'
            : given.map((file) => file.name).join(', '),
        actions: [
          OutlinedButton(
            onPressed: () async {
              if (await pickFiles(context) case PickedFiles(:final files)) {
                set(files);
              }
            },
            child: const Text('Choose files'),
          ),
        ],
      ),
    ),
  ),
);
//<

//> picture
Widget picture(BuildContext context) => Held(
  // The texture a player gives; in a browser, ElementPicture(video).
  () => PictureHost(TexturePicture(ValueNotifier(null))),
  builder: (context, host, _) => PictureSurface(
    host: host,
    placeholder: const ColoredBox(
      color: Colors.black,
      child: Center(
        child: Icon(Icons.movie_outlined, color: Colors.white54, size: 48),
      ),
    ),
  ),
);

//<

//> remote
Widget remote(BuildContext context) => Held(
  () => Offset.zero,
  builder: (context, moved, set) => SystemKeysArea(
    child: PointerLockArea(
      onMotion: (delta) => set(moved + delta),
      child: PointerPictureArea(
        picture: _square,
        child: Focus(
          child: Builder(
            builder: (context) => InkWell(
              canRequestFocus: false,
              onTap: () {
                Focus.of(context).requestFocus();
                PointerLock.of(context).request();
              },
              child: ValueListenableBuilder(
                valueListenable: systemKeys,
                builder: (context, keys, _) => EmptyState(
                  icon: Icons.desktop_windows_outlined,
                  title: 'Click to lock the pointer here',
                  body:
                      'System keys: ${keys.name}. Moved ${moved.dx.round()}, '
                      '${moved.dy.round()}. Ctrl+Alt+Shift+Escape gives both back.',
                ),
              ),
            ),
          ),
        ),
      ),
    ),
  ),
);

// The pointer the other computer shows: here a red square of 16 pixels.
final _square = PointerPicture(
  Uint8List.fromList([
    for (var i = 0; i < 256; i++) ...const [220, 40, 40, 255],
  ]),
  width: 16,
  height: 16,
);
//<
