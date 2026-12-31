import 'package:caney/diff.dart' show DiffLimits, DiffView, readDiff;
import 'package:material_ui/material_ui.dart';

import 'file_sample.dart';
import 'file_viewer.dart';
import '../../theme/look.dart' show monospaceFont;

/// A unified diff (`git diff`, `diff -u`, a `.patch` file) as caney draws one: each file under its name, its lines numbered and
/// their code coloured.
class DiffViewer extends FileViewer {
  const DiffViewer();

  static const String viewerId = 'diff';

  @override
  String get id => viewerId;
  @override
  String get labelKey => 'files.viewer.diff';
  @override
  Set<String> get mimeTypes => const {'text/x-diff', 'text/x-patch'};
  @override
  int get priority => 10;

  @override
  bool canShow(FileSample sample) => sample.isText;

  @override
  Widget build(BuildContext context, FileViewRequest request) {
    // All of what the host read of the file, which the host already bounds.
    final diff = request.sample.memo('diff', () {
      final text = request.sample.text ?? '';
      return readDiff(text, limits: DiffLimits(chars: text.length + 1, lines: text.length + 1));
    });
    return DiffView(
      key: const ValueKey('diff lines'),
      diff: diff,
      contextLines: null,
      style: const TextStyle(fontFamily: monospaceFont, fontSize: 12),
    );
  }
}
