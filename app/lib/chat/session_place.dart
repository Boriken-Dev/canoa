/// Where a conversation's agent works, as the person reads it: the folder and the computer.
library;

import 'package:flutter/foundation.dart' show kIsWeb;

import '../l10n/app_text.dart';
import '../session_store.dart';

/// The computer a conversation's agent works on. In the browser's extension the page's own address names no computer, so the
/// person's is said.
String sessionHost(AppText t, ChatSession session) => switch (session.place) {
  SessionPlace.local || SessionPlace.host when kIsWeb && Uri.base.scheme.endsWith('extension') => t('place.this_computer'),
  SessionPlace.local || SessionPlace.host => kIsWeb ? Uri.base.authority : 'Local',
  SessionPlace.peer => session.host ?? session.agent,
  _ => session.agent,
};

/// The name of the folder the conversation works in; null where none is known, and for a chat, whose folder is not shown.
String? sessionFolder(ChatSession session) => session.kind == SessionKind.chat
    ? null
    : session.cwd?.split(RegExp(r'[\\/]')).where((part) => part.isNotEmpty).lastOrNull;
