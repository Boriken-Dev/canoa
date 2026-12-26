import 'package:canoa/chat/run_in_terminal.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  test('a path of plain characters is typed as it is', () {
    for (final path in ['/home/ana/app/main.dart', 'C:/work/niño_1.txt', '/srv/a+b=c-d/界.md']) {
      expect(pathForPrompt(path), path);
    }
  });

  test('a path a shell would take apart is quoted', () {
    for (final path in ['/home/ana/my notes.md', r'C:\work\main.dart', '/a/b;c', "/a/it's", '/a/x&y', '/a/(1)', '/a/*', '/a/b,c', '/a/~b', '/a/b|c', '/a/>b', '/a/#b']) {
      expect(pathForPrompt(path), '"$path"');
    }
  });

  test('a path that means something inside quotes too, or cannot be seen whole, is not typed', () {
    for (final path in [r'/a/$(touch b)', '/a/`touch b`', '/a/b"; touch c; "', '/a/!!', '/a/%PATH%', '/a/b\ntouch c', '/a/b\rc', '/a/\x1b[2J', '/a/\u202egpj.sh', '/a/b\u201d; c', '/a/\u2028b', '/a/\u200bb', r'C:\work\', '']) {
      expect(pathForPrompt(path), isNull, reason: path);
    }
  });
}
