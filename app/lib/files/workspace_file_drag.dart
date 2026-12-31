import 'package:caney/pictures.dart' show PictureUnfit;

import '../desktop/control_client.dart' show hostWords;
import '../l10n/app_text.dart';
import '../served/host_files.dart';
import '../session_store.dart';

/// A file of the workspace as it is dragged out of the Files tree: the composer takes it as an attachment, and so does the tree's own
/// "Add to the message". Its bytes are read from the host as it is dropped, never as the drag starts.
final class WorkspaceFileDrag {
  const WorkspaceFileDrag({required this.name, required this.path, required this.read});

  final String name;
  final String path;

  /// Reads the file from the host it is on, the most an attachment can be and one byte more.
  final Future<HostFileRead> Function() read;

  /// What the host is asked for: an image can be the most an attachment holds, and text less, so one byte past it says it is too large.
  static const int readLimit = maxAttachedImage + 1;
}

/// Attaches [file] to the next message of [session]; why it could not be, for the person to read, or null.
Future<String?> attachWorkspaceFile(SessionStore store, ChatSession session, WorkspaceFileDrag file,
    {required String Function(String name, PictureUnfit why) unfit}) async {
  final words = AppText.current;
  final HostFileRead read;
  try {
    read = await file.read();
  } on Object catch (error) {
    return hostWords(error);
  }
  final bytes = read.bytes;
  if (read.truncated) return words('files.attach_large', {'name': file.name});
  if (bytes == null) return words('files.attach_binary', {'name': file.name});
  return store.addAttachmentFitted(session, file.name, bytes, mimeType: read.mime, unfit: unfit);
}
