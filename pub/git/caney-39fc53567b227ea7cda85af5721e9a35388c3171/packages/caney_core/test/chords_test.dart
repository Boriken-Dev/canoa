import 'package:caney_core/chords.dart';
import 'package:test/test.dart';

void main() {
  Chord? read(String text, {bool apple = false}) =>
      Chord.parse(text, apple: apple);

  test('names, aliases and Mod', () {
    expect(read('k'), const Chord('K'));
    expect(read('K'), const Chord('K'));
    expect(read('return'), const Chord('Enter'));
    expect(read('arrowup'), const Chord('Up'));
    expect(read('PageUp'), const Chord('PageUp'));
    expect(read('f5'), const Chord('F5'));
    expect(read('comma'), const Chord(','));
    expect(
      read('Ctrl + Shift + K'),
      const Chord('K', control: true, shift: true),
    );
    expect(read('⌘+k'), const Chord('K', meta: true));
    expect(read('Mod+K'), const Chord('K', control: true));
    expect(read('Mod+K', apple: true), const Chord('K', meta: true));
    expect(read('option+⇧+/'), const Chord('/', alt: true, shift: true));
    expect(read('F24'), const Chord('F24'));
    expect(read('F25'), isNull);
    expect(read(''), isNull);
    expect(read('Ctrl'), isNull);
    expect(read('Ctrl+Nope'), isNull);
    expect(read('Foo+K'), isNull);
  });

  test('alone, equality and text that parses back', () {
    const plain = Chord('Enter');
    const held = Chord('K', control: true, meta: true, alt: true, shift: true);
    expect(plain.alone, isTrue);
    expect(held.alone, isFalse);
    expect(read('return'), plain);
    expect(read('Enter'), plain);
    expect(read('Ctrl+Cmd+Alt+Shift+K'), held);
    expect(held.toString(), 'Ctrl+Cmd+Alt+Shift+K');
    expect(read(held.toString()), held);
    expect(read(','), const Chord(','));
    expect(const Chord(',').toString(), ',');
    expect(read(const Chord('PageUp').toString()), const Chord('PageUp'));
  });

  test('labels', () {
    expect(
      chordLabel('Mod+K and Mod+Enter', apple: false),
      'Ctrl+K and Ctrl+Enter',
    );
    expect(chordLabel('press mod+k', apple: false), 'press mod+k');
    expect(chordLabel('Ctrl+Mod+I', apple: true), '⌃⌘I');
    expect(chordLabel('Alt+Shift+K', apple: true), '⌥⇧K');
    expect(chordLabel('Mod+PageUp', apple: true), '⌘PageUp');
    expect(chordLabel('Use Ctrl+K to go.', apple: true), 'Use ⌃K to go.');
    expect(chordLabel('no chord here', apple: true), 'no chord here');
  });
}
