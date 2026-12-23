// A desktop app of two windows, each drawing the same panel: a drop area and a button for each call of
// `package:caney/window_files.dart`. What a call returned is written under the buttons.
//
//   flutter build windows
//
// Dropping a file on a window does nothing on a desktop (see `FileDropArea`), which the panel shows by its words.
import 'dart:io';
import 'dart:typed_data';

import 'package:caney/caney.dart';
import 'package:flutter/widgets.dart';

void main() => WindowsHost.run(const _App());

final class _App extends StatelessWidget {
  const _App();

  @override
  Widget build(BuildContext context) => WidgetsApp(
    color: const Color(0xFF204060),
    debugShowCheckedModeBanner: false,
    pageRouteBuilder: <T>(settings, builder) => PageRouteBuilder<T>(
      settings: settings,
      pageBuilder: (context, _, _) => builder(context),
    ),
    home: const _Panel(),
  );
}

const _style = TextStyle(fontSize: 14, color: Color(0xFF000000));

final class _Panel extends StatefulWidget {
  const _Panel();

  @override
  State<_Panel> createState() => _PanelState();
}

final class _PanelState extends State<_Panel> {
  String _said = 'nothing yet';

  void _say(String text) {
    if (mounted) setState(() => _said = text);
  }

  Widget _button(String label, VoidCallback onTap) => GestureDetector(
    onTap: onTap,
    child: Container(
      padding: const EdgeInsets.all(8),
      color: const Color(0xFFDDDDDD),
      child: Text(label, style: _style),
    ),
  );

  Future<void> _pick(bool multiple) async {
    final answer = await pickFiles(context, multiple: multiple);
    _say(switch (answer) {
      PickedFiles(:final files) =>
        'picked ${[for (final file in files) '${file.name} (${file.size} bytes) ${file.path}'].join(', ')}',
      PickCancelled() => 'cancelled',
      PickRefused() => 'refused',
    });
  }

  Future<void> _save({String? folder}) async {
    final answer = await saveFile(
      context,
      name: 'caney saved.txt',
      bytes: Uint8List.fromList('saved by caney\n'.codeUnits),
      mimeType: 'text/plain',
      folder: folder,
    );
    _say(switch (answer) {
      Saved(:final path) => 'saved ${path ?? 'somewhere'}',
      SaveCancelled() => 'cancelled',
      SaveRefused() => 'refused',
    });
  }

  @override
  Widget build(BuildContext context) {
    final windows = AppWindows.of(context);
    return ColoredBox(
      color: const Color(0xFFFFFFFF),
      child: Padding(
        padding: const EdgeInsets.all(16),
        child: Column(
          crossAxisAlignment: CrossAxisAlignment.stretch,
          children: [
            Text('view ${View.of(context).viewId}', style: _style),
            const SizedBox(height: 12),
            FileDropArea(
              onFiles: (files) =>
                  _say('dropped ${files.map((file) => file.name).join(', ')}'),
              child: const ColoredBox(
                color: Color(0xFFCCDDEE),
                child: SizedBox(
                  height: 56,
                  child: Center(
                    child: Text(
                      'drop area (a desktop does not deliver drops)',
                      style: _style,
                    ),
                  ),
                ),
              ),
            ),
            const SizedBox(height: 12),
            Wrap(
              spacing: 8,
              runSpacing: 8,
              children: [
                _button('open a window', () {
                  final handle = windows.open(
                    WindowRequest(
                      kind: 'panel',
                      title: 'caney files',
                      size: const Size(640, 480),
                      builder: (_) => const _App(),
                    ),
                  );
                  if (handle == null) {
                    _say('no window: ${windows.lastRefusal?.name}');
                  }
                }),
                _button('pick one', () => _pick(false)),
                _button('pick several', () => _pick(true)),
                _button(
                  'open a link',
                  () async => _say(
                    'openLink: ${await openLink(context, Uri.parse('https://example.com/'))}',
                  ),
                ),
                _button('open a link that comes later', () async {
                  final answer = await openLinkWhen(
                    context,
                    Future.delayed(
                      const Duration(seconds: 1),
                      () => Uri.parse('https://example.com/'),
                    ),
                  );
                  _say('openLinkWhen: $answer');
                }),
                _button('save (asks)', () => _save()),
                _button(
                  'save in the temp folder',
                  () => _save(folder: Directory.systemTemp.path),
                ),
              ],
            ),
            const SizedBox(height: 12),
            Text(_said, style: _style),
          ],
        ),
      ),
    );
  }
}
