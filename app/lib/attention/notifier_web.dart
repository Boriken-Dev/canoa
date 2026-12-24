import 'package:flutter/foundation.dart' show ValueListenable, VoidCallback;

import 'notifier.dart' show followAttention;

/// A page's notices carry the page's own icon, which the browser takes from it.
Future<String?> noticeIcon() async => null;

/// Whether the person is looking at the page or any window of it: the app's windows' own answer.
VoidCallback watchAttention(ValueListenable<bool> attended, void Function(bool attended) onChange) => followAttention(attended, onChange);
