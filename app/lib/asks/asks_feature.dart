/// "For you" in the app: the host's asks as every view of them shares them, and what those views need of the app around them.
library;

import 'package:canoa_client/asks/ask.dart';
import 'package:canoa_client/asks/asks_model.dart';
import 'package:flutter/foundation.dart';

import '../listenable.dart';
import '../served/host_files.dart' show HostFileRead;

/// What the views of the asks ask of the app. A null member is something this app cannot do, and the views leave it out.
final class AsksActions {
  const AsksActions({this.conversationTitle, this.openConversation, this.readFile, this.workspaceName});

  /// What the conversation an ask came from is called here; null when this app knows none.
  final String? Function(Ask ask)? conversationTitle;

  /// Brings that conversation forward, opening it again if it is closed.
  final Future<void> Function(Ask ask)? openConversation;

  /// Reads a file an ask refers to, at a path of the host's.
  final Future<HostFileRead> Function(String path)? readFile;

  /// A workspace as the app writes it, from the host's spelling of its folder.
  final String? Function(String workspace)? workspaceName;
}

/// The asks of the app's host.
final class AsksFeature {
  AsksFeature(this.model, {this.actions = const AsksActions(), this.show});

  /// The id of the rail's section.
  static const section = 'asks';

  final AsksModel model;
  AsksActions actions;

  /// Brings the app's list of asks forward.
  VoidCallback? show;

  /// The ask a view of the list is to bring up, set by [reveal].
  final ValueNotifier<String?> revealed = ValueNotifier(null);

  /// How many asks wait for the person, for the rail.
  late final ValueListenable<int> due = _Due(model);

  /// Shows the ask [id] in the list of all conversations.
  void reveal(String id) {
    // Set again even when it is the same ask, which the view was told of before.
    revealed.value = null;
    revealed.value = id;
    show?.call();
  }

  void dispose() {
    revealed.dispose();
    model.dispose();
  }
}

/// [AsksModel.dueCount] as a value the frame listens to.
final class _Due implements ValueListenable<int> {
  _Due(this.model);

  final AsksModel model;

  @override
  int get value => model.dueCount();

  @override
  void addListener(VoidCallback listener) => model.listenable.addListener(listener);

  @override
  void removeListener(VoidCallback listener) => model.listenable.removeListener(listener);
}

/// A folder of the host's spelling as its last part.
String folderName(String workspace) {
  final parts = workspace.split(RegExp(r'[\\/]')).where((part) => part.isNotEmpty);
  return parts.isEmpty ? workspace : parts.last;
}
