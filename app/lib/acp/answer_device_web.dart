import 'package:canoa_client/acp/answers.dart' show AnswerDevice;
import 'package:web/web.dart' as web;

AnswerDevice currentAnswerDevice() {
  final agent = web.window.navigator.userAgent;
  // Each of these names the ones after it too, so the order matters.
  final name = agent.contains('Edg')
      ? 'Edge'
      : agent.contains('Firefox')
      ? 'Firefox'
      : agent.contains('Chrome')
      ? 'Chrome'
      : agent.contains('Safari')
      ? 'Safari'
      : null;
  final protocol = web.window.location.protocol;
  if (protocol.endsWith('-extension:')) return AnswerDevice('extension', name);
  final phone = agent.contains('Mobi') || agent.contains('Android') || agent.contains('iPhone');
  return AnswerDevice(phone ? 'phone' : 'browser', name);
}
