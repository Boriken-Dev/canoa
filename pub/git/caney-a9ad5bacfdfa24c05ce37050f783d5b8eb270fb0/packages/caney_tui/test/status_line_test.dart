import 'package:caney_tui/caney_tui.dart';
import 'package:test/test.dart';

const _parts = [
  StatusPart('agent', priority: 3),
  StatusPart('model', priority: 1, style: Style.code),
  StatusPart(''),
  StatusPart('mode', priority: 1),
  StatusPart('9% left', priority: 2, style: Style.warning),
];

String? _text(Iterable<StatusPart> parts, int columns) {
  final lines = statusLine(parts, columns: columns);
  return lines.isEmpty ? null : lines.single.map((span) => span.text).join();
}

void main() {
  test('the lowest priority goes first, and the last one is cut', () {
    expect(_text(_parts, 30), 'agent · model · mode · 9% left');
    expect(_text(_parts, 29), 'agent · model · 9% left');
    expect(_text(_parts, 22), 'agent · 9% left');
    expect(_text(_parts, 14), 'agent');
    expect(_text(_parts, 3), 'age');
  });

  test('wide characters count as two, and a line end is a space', () {
    const parts = [StatusPart('漢字', priority: 1), StatusPart('a\nb')];
    expect(_text(parts, 10), '漢字 · a b');
    expect(_text(parts, 9), '漢字');
  });

  test('nothing to say is no line', () {
    expect(_text(const [], 80), isNull);
    expect(_text(const [StatusPart(' '), StatusPart('\n')], 80), isNull);
  });

  test('a part keeps its style', () {
    final line = statusLine(_parts, columns: 80).single;
    expect(line.last.style, Style.warning);
    expect(line[1].style, Style.dim);
  });
}
