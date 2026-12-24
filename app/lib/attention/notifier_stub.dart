import 'package:flutter/foundation.dart' show ValueListenable, VoidCallback;

/// A platform with neither `dart:io` nor a browser: nobody is said to be looking.
VoidCallback watchAttention(ValueListenable<bool> attended, void Function(bool attended) onChange) {
  onChange(false);
  return () {};
}
