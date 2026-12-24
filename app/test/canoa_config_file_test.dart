// Where a page may look for its canoa.cfg.
import 'package:canoa/config/canoa_config_file.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  test('a page a host serves has its canoa.cfg beside it, and an extension\'s own page has none to fetch', () {
    expect(configBesidePage(Uri.parse('http://127.0.0.1:7800/')), isTrue);
    expect(configBesidePage(Uri.parse('https://canoa.example/app/')), isTrue);
    expect(configBesidePage(Uri.parse('chrome-extension://abcdefghijklmnopabcdefghijklmnop/ui/index.html')), isFalse);
    expect(configBesidePage(Uri.parse('file:///app/index.html')), isFalse);
  });
}
