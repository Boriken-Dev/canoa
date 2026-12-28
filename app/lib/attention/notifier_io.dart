import 'dart:io' show Platform;

import 'package:flutter/foundation.dart';

import 'notice_icon.dart';

/// The file of the icon Windows shows on the app's notices, from the brand's mark; null elsewhere, which has no use for one, and
/// where it cannot be written, which leaves the notices without an icon of their own.
Future<String?> noticeIcon() async {
  if (!Platform.isWindows) return null;
  try {
    return await writeNoticeIcon();
  } on Object catch (error) {
    debugPrint('the icon of the notices could not be written: $error');
    return null;
  }
}
