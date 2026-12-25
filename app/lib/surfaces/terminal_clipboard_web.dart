import 'dart:js_interop';

import 'package:flutter/foundation.dart' show VoidCallback;
import 'package:web/web.dart' as web;

/// A browser delivers a keyboard paste as a `paste` event on the page, which needs no permission; reading the clipboard from a
/// script does, and is refused outside a secure context.
const pastesByEvent = true;

const _usePasteKey = 'Paste with the keyboard instead (Ctrl+V, or Cmd+V on a Mac), which needs no permission';

/// What is said when the browser would not take the text, would not give the clipboard's, or did not answer the person's question.
const copyRefused = 'The browser did not let this page copy the text. Try again from the keyboard or the menu.';
const readRefused = 'The browser did not let this page read the clipboard. $_usePasteKey, or allow this site to read the clipboard (it is only allowed over HTTPS or on localhost).';
const readUnanswered = 'The browser did not answer in time. $_usePasteKey.';

/// Listens for `paste` on the whole [document] a view is drawn in (the page's own when it is null), before
/// that document's own handlers; a paste the handler takes is not given to them, so the browser's hidden text field does not type it a
/// second time. A view moved to a window of its own gets its pastes in that window's document, not the opener's.
VoidCallback listenPaste(bool Function(String text) handler, {Object? document}) {
  final into = (document as web.Document?) ?? web.document;
  final listener = ((web.Event event) {
    final text = (event as web.ClipboardEvent).clipboardData?.getData('text/plain') ?? '';
    if (text.isNotEmpty && handler(text)) {
      event.preventDefault();
      event.stopImmediatePropagation();
    }
  }).toJS;
  into.addEventListener('paste', listener, true.toJS);
  return () => into.removeEventListener('paste', listener, true.toJS);
}
