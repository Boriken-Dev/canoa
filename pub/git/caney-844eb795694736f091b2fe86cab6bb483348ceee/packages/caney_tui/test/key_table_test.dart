import 'package:caney_core/chords.dart';
import 'package:caney_tui/caney_tui.dart';
import 'package:test/test.dart';

KeySpec spec(String id, String keys, [String what = 'does']) =>
    KeySpec(id: id, what: what, keys: keys);

void main() {
  test('Mod is Ctrl, and the later spec wins', () {
    final table = KeyTable([
      spec('first', 'Mod+K', 'First'),
      spec('second', 'Ctrl+K', 'Second'),
      spec('mark', '/'),
    ]);
    expect(table.idOf(const Stroke.chord(Chord('K', control: true))), 'second');
    expect(table.idOf(const Stroke.typed('k')), isNull);
    expect(table.idOf(const Stroke.typed('/')), 'mark');
    expect(table.idOf(const Stroke.typed('j')), isNull);
    expect(table.keys('first'), 'Ctrl+K');
    expect(table.help, [
      (keys: 'Ctrl+K', what: 'First'),
      (keys: 'Ctrl+K', what: 'Second'),
      (keys: '/', what: 'does'),
    ]);
    expect(table.takenBy('mod + k')?.id, 'first');
    expect(table.takenBy('Ctrl+K', except: 'first')?.id, 'second');
    expect(table.rejected, isEmpty);
  });

  test('one typed character runs that key alone, and a paste never does', () {
    final table = KeyTable([spec('go', 'J'), spec('find', '/')]);
    expect(table.idOf(const Stroke.typed('j')), 'go');
    expect(table.idOf(const Stroke.typed('J')), 'go');
    expect(table.idOf(const Stroke.typed('jj')), isNull);
    expect(table.idOf(const Stroke.typed('12')), isNull);
    expect(table.idOf(const Stroke.pasted('j')), isNull);
    expect(table.idOf(const Stroke.pasted('/')), isNull);
    expect(table.idOf(const Stroke.chord(Chord('J', control: true))), isNull);
  });

  test('overrides match a shortcut table', () {
    final table = KeyTable(
      [spec('go', 'Ctrl+K'), spec('stop', 'Ctrl+C', 'Stop')],
      overrides: {
        'go': 'none',
        'stop': '  ',
        'missing': 'Ctrl+D',
        'go2': 'nope',
      },
    );
    expect(table.keys('go'), '');
    expect(table.idOf(const Stroke.chord(Chord('K', control: true))), isNull);
    expect(table.idOf(const Stroke.chord(Chord('C', control: true))), 'stop');
    expect(table.keys('stop'), 'Ctrl+C');
    expect(table.rejected, ['missing', 'go2']);
    expect(table.help, [(keys: 'Ctrl+C', what: 'Stop')]);
    expect(KeyTable.none, 'none');
  });

  test(
    'a chord no terminal sends is left out, and an override of one is rejected',
    () {
      final table = KeyTable(
        [
          spec('tab', 'Ctrl+I', 'Tab'),
          spec('enter', 'Ctrl+M'),
          spec('line', 'Ctrl+J'),
          spec('back', 'Ctrl+H'),
          spec('cmd', 'Cmd+K'),
          spec('both', 'Ctrl+Shift+K'),
          spec('digit', 'Ctrl+1'),
          spec('mark', 'Ctrl+,'),
          spec('go', 'Ctrl+K', 'Go'),
        ],
        overrides: {'go': 'Ctrl+Shift+A'},
      );
      expect(table.help, [(keys: 'Ctrl+K', what: 'Go')]);
      expect(table.rejected, ['go']);
      expect(table.keys('go'), 'Ctrl+K');
      expect(table.idOf(const Stroke.chord(Chord('K', control: true))), 'go');
      expect(table.idOf(const Stroke.chord(Chord('I', control: true))), 'tab');
      expect(
        KeyTable([spec('go', 'Ctrl+K')], overrides: {'go': 'Cmd+K'}).rejected,
        ['go'],
      );
      expect(KeyTable([spec('wide', 'Ctrl+Alt+K', 'Wide')]).help, [
        (keys: 'Ctrl+Alt+K', what: 'Wide'),
      ]);
    },
  );

  test('a bad default or a repeated id is refused', () {
    expect(() => KeyTable([spec('go', 'nope')]), throwsArgumentError);
    expect(
      () => KeyTable([spec('go', 'K'), spec('go', 'J')]),
      throwsArgumentError,
    );
  });
}
