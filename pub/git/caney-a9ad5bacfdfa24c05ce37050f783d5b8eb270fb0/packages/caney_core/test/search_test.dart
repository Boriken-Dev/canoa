import 'package:caney_core/search.dart';
import 'package:test/test.dart';

void main() {
  test('letters with marks are found by the plain ones, and the other way', () {
    expect(
      foldForSearch('CAMIÓN Ñandú Łódź Straße'),
      'camion nandu lodz straße',
    );
    // A mark written after its letter, as some file systems do.
    expect(foldForSearch('camio\u0301n'), 'camion');
    expect(foldForSearch('İstanbul'), 'istanbul');
  });

  test('every word has to be there, in any order', () {
    expect(SearchWords(' rojo  CAMIÓN ').areIn('El camion rojo'), isTrue);
    expect(SearchWords('camion azul').areIn('El camion rojo'), isFalse);
    expect(SearchWords(' ').isEmpty, isTrue);
    expect(SearchWords(' ').areIn(''), isTrue);
  });

  test('an equal label comes first, then one that begins with it', () {
    final given = ['do open', 'open all', 'other', 'Open', 'open it'];
    List<String> best(String query) => SearchWords(query).best(
      given,
      label: (item) => item,
      also: (item) => item == 'other' ? 'open' : '',
    );
    expect(best('open'), ['Open', 'open all', 'open it', 'do open', 'other']);
    expect(best(''), given);
    expect(best(''), isNot(same(given)));
  });

  test('groups come where their first item does, and none before them', () {
    expect(
      inGroups([
        ('b', 1),
        ('a', 2),
        (null, 3),
        ('b', 4),
      ], (item) => item.$1).map((item) => item.$2),
      [3, 1, 4, 2],
    );
  });
}
