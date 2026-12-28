/// Where the answers this app gives come from, for the record the host keeps of who answered.
library;

import 'package:canoa_client/acp/answers.dart' show AnswerDevice;

import 'answer_device_stub.dart' if (dart.library.js_interop) 'answer_device_web.dart' as platform;

export 'package:canoa_client/acp/answers.dart' show AnswerDevice;

/// The app, a phone, or a browser by its name.
AnswerDevice currentAnswerDevice() => platform.currentAnswerDevice();
