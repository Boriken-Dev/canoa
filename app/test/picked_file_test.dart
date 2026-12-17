import 'dart:convert';
import 'dart:typed_data';

import 'package:canoa/chat/picked_file.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  test('a picked file is read through its reader, never through a path', () async {
    var reads = 0;
    final file = PickedXFile(
      name: 'notes.txt',
      length: 5,
      mimeType: 'text/plain',
      read: () async {
        reads++;
        return Uint8List.fromList(utf8.encode('hello'));
      },
    );
    expect(file.name, 'notes.txt');
    expect(file.path, isEmpty);
    expect(file.mimeType, 'text/plain');
    expect(await file.length(), 5);
    expect(utf8.decode(await file.readAsBytes()), 'hello');
    expect(await file.readAsString(), 'hello');
    expect(utf8.decode(await file.openRead(1, 3).first), 'el');
    expect(reads, 3);
  });
}
