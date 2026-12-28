import 'package:canoa_client/acp/answers.dart' show AnswerDevice;
import 'package:flutter/foundation.dart';

AnswerDevice currentAnswerDevice() => switch (defaultTargetPlatform) {
  TargetPlatform.android || TargetPlatform.iOS => const AnswerDevice('phone'),
  _ => const AnswerDevice('app'),
};
