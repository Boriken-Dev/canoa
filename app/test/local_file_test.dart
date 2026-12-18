// The file a form asks the person to pick from their own device: read through the chat's picker, which in a browser reads the chosen
// `File` itself, and handed on as bytes the control methods carry as base64.
import 'dart:convert';
import 'dart:typed_data';

import 'package:canoa/chat/picked_file.dart';
import 'package:canoa/settings/local_file.dart';
import 'package:file_selector_platform_interface/file_selector_platform_interface.dart';
import 'package:flutter_test/flutter_test.dart';

final class _Picker extends FileSelectorPlatform {
  List<XFile> chosen = const [];
  int asked = 0;

  @override
  Future<List<XFile>> openFiles({List<XTypeGroup>? acceptedTypeGroups, String? initialDirectory, String? confirmButtonText}) async {
    asked++;
    return chosen;
  }
}

void main() {
  late FileSelectorPlatform before;
  late _Picker picker;

  setUp(() {
    before = FileSelectorPlatform.instance;
    picker = _Picker();
    FileSelectorPlatform.instance = picker;
  });
  tearDown(() => FileSelectorPlatform.instance = before);

  test('the first file the person chose is handed on with its name and its bytes, and base64 is what a control method carries', () async {
    final bytes = Uint8List.fromList([0x30, 0x82, 0x01, 0xFF, 0x00, 0x80]);
    picker.chosen = [
      PickedXFile(name: 'office.p12', length: bytes.length, read: () async => bytes),
      PickedXFile(name: 'other', length: 1, read: () async => Uint8List(1)),
    ];
    final file = await pickLocalFile();
    expect(picker.asked, 1);
    expect(file?.name, 'office.p12');
    expect(file?.bytes, bytes);
    expect(fileValue(file!), base64Encode(bytes));
  });

  test('a person who chose nothing gives nothing', () async {
    picker.chosen = const [];
    expect(await pickLocalFile(), isNull);
    expect(picker.asked, 1);
  });

  test('a size is said in words', () {
    expect(fileSize(0), '0 B');
    expect(fileSize(812), '812 B');
    expect(fileSize(3482), '3.4 KiB');
    expect(fileSize(1258291), '1.2 MiB');
  });
}
