import 'dart:js_interop';

import 'package:flutter/foundation.dart' show VoidCallback;
import 'package:web/web.dart' as web;

import 'terminal_clipboard.dart' show ClipboardRefused;

/// A browser delivers a keyboard paste as a `paste` event on the page, which needs no permission; reading the clipboard from a
/// script does, and is refused outside a secure context.
const pastesByEvent = true;

const _usePasteKey = 'Paste with the keyboard instead (Ctrl+V, or Cmd+V on a Mac), which needs no permission';

/// Writes with the clipboard API where the page may use it, else with a copy command on a hidden field; both need the person's own
/// key or click to be running.
Future<void> writeText(String text, {Object? document}) async {
  final window = _windowOf(document);
  if (window.isSecureContext) {
    try {
      await window.navigator.clipboard.writeText(text).toDart;
      return;
    } on Object {
      // Refused (no focus, no gesture): the copy command below still has the gesture the caller is running in.
    }
  }
  if (!_copyCommand(window.document, text)) {
    throw const ClipboardRefused('The browser did not let this page copy the text. Try again from the keyboard or the menu.');
  }
}

bool _copyCommand(web.Document document, String text) {
  final body = document.body;
  if (body == null) return false;
  final holder = document.createElement('textarea') as web.HTMLTextAreaElement;
  holder.value = text;
  holder.setAttribute('readonly', '');
  holder.style
    ..position = 'fixed'
    ..left = '-9999px'
    ..opacity = '0';
  final before = document.activeElement;
  body.append(holder);
  try {
    holder.select();
    return document.execCommand('copy');
  } finally {
    holder.remove();
    if (before case final web.HTMLElement element) element.focus();
  }
}

Future<String?> readText({Object? document}) async {
  final window = _windowOf(document);
  if (!window.isSecureContext) {
    throw const ClipboardRefused('The browser only lets a page read the clipboard over HTTPS or on localhost. $_usePasteKey.');
  }
  try {
    final text = (await window.navigator.clipboard.readText().toDart).toDart;
    return text.isEmpty ? null : text;
  } on Object {
    throw const ClipboardRefused('The browser did not let this page read the clipboard. $_usePasteKey, or allow this site to read the clipboard.');
  }
}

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

/// The window of a view's [document]: a copy or a clipboard read acts through it, not through the opener's `web.window`.
web.Window _windowOf(Object? document) => (document as web.Document?)?.defaultView ?? web.window;
