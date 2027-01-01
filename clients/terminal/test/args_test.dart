import 'dart:io';

import 'package:canoa_terminal/args.dart';
import 'package:canoa_terminal/host_session.dart';
import 'package:test/test.dart';

void main() {
  test('flags stop at the program', () {
    final parsed = TuiArgs.parse([
      '--plain',
      '--host',
      'other',
      '--agent',
      'echo',
      '--resume',
      'abc',
      'prog',
      '--resume',
    ]);
    expect(parsed.plain, isTrue);
    expect(parsed.quiet, isFalse);
    expect(TuiArgs.parse(['--quiet']).quiet, isTrue);
    expect(TuiArgs.parse(['--quiet', '--plain']).plain, isTrue);
    expect(parsed.host, 'other');
    expect(parsed.agent, 'echo');
    expect(parsed.resume, isTrue);
    expect(parsed.resumeId, 'abc');
    expect(parsed.program, ['prog', '--resume']);
    expect(parsed.opensHost, isFalse);
    expect(TuiArgs.parse(['--resume']).opensHost, isTrue);
    expect(TuiArgs.parse(['--resume']).resumeId, isNull);
    expect(() => TuiArgs.parse(['--agent']), throwsFormatException);
    expect(() => TuiArgs.parse(['--host', '--plain']), throwsFormatException);
    expect(() => TuiArgs.parse(['--help']), throwsFormatException);
  });

  test('one agent, a remembered one, or a missing name', () {
    const echo = HostAgent('echo', 'Echo');
    const other = HostAgent('other', 'Other');
    expect(
      agentToOpen(const [echo], named: null, remembered: null)?.name,
      'echo',
    );
    expect(agentToOpen(const [echo, other], remembered: other)?.name, 'other');
    expect(agentToOpen(const [echo, other]), isNull);
    expect(agentToOpen(const [echo, other], named: 'echo')?.name, 'echo');
    expect(agentToOpen(const [echo], named: 'missing'), isNull);
    final sessions = [
      ListedSession(
        historyId: 'h1',
        sessionId: 's1',
        entry: 'other',
        title: 'Later',
        updated: DateTime.utc(2026, 2, 1),
        cwd: Directory.current.path,
      ),
      ListedSession(
        historyId: 'h0',
        sessionId: 's0',
        entry: 'echo',
        title: 'Earlier',
        updated: DateTime.utc(2026, 1, 1),
        cwd: Directory.current.path,
      ),
    ];
    expect(rememberedAgent(const [echo, other], sessions)?.name, 'other');
    expect(rememberedAgent(const [echo], sessions)?.name, 'echo');
    expect(sessions.first.named('h1'), isTrue);
    expect(sessions.first.named('s1'), isTrue);
    expect(sessions.first.named('no'), isFalse);
  });

  test('the same folder ignores a trailing separator', () {
    final cwd = Directory.current.absolute.path;
    final extra = cwd.endsWith(Platform.pathSeparator)
        ? cwd
        : '$cwd${Platform.pathSeparator}';
    expect(sameFolder(cwd, extra), isTrue);
    expect(sameFolder(cwd, '$cwd${Platform.pathSeparator}other'), isFalse);
  });
}
