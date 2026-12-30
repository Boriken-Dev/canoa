import 'package:canoa/desktop/control_client.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  test('hostWords unwraps ControlFailed, StateError and Exception prefixes', () {
    expect(hostWords(const ControlFailed(-32001, 'permission denied')), 'permission denied');
    expect(hostWords(StateError('host closed')), 'host closed');
    expect(hostWords(Exception('boom')), 'boom');
    expect(hostWords('plain failure'), 'plain failure');
  });
}
