import 'dart:convert';
import 'dart:io';

import 'package:canoa/theme/look.dart';
import 'package:canoa/theme/vendor_looks.dart';

/// What `looks/list` answers: the documents the vendor crates carry, read from the repository.
Map<String, Object?> crateLooks() => {
  'looks': [
    for (final path in ['../extensions/canoa-claude/looks/claude.json', '../extensions/canoa-codex/looks/chatgpt.json'])
      jsonDecode(File(path).readAsStringSync()),
  ],
};

/// Gives the app the families a host would list, as an app connected to one has them.
void listCrateLooks() => vendorLooks.adopt(crateLooks());

/// The families the vendor crates carry, by the ids and labels of their documents.
const claudeLook = 'claude';
const chatgptLook = 'chatgpt';

/// Every family a host listing the crates' documents offers: the built-in ones, then the crates'.
const allLooks = [canoaLookId, terminalLookId, claudeLook, chatgptLook];
