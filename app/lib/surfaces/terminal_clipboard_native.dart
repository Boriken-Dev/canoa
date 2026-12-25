import 'package:flutter/foundation.dart' show VoidCallback;

/// A desktop or phone app reads and writes the clipboard through its engine, with no permission to ask.
const pastesByEvent = false;

/// What is said when the system would not take the text, would not give the clipboard's, or did not answer.
const copyRefused = 'The system did not take the text onto the clipboard.';
const readRefused = 'The system did not give the clipboard\'s text.';
const readUnanswered = 'The system did not answer in time.';

/// No paste event comes from outside the app, so the handler is never called.
VoidCallback listenPaste(bool Function(String text) handler, {Object? document}) => () {};
