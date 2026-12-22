// The file a form asks the person to pick from their own device: read through caney's picker, which in a browser reads the chosen
// `File` itself, and handed on as bytes the control methods carry as base64.
import 'dart:convert';
import 'dart:io';
import 'dart:typed_data';

import 'package:canoa/settings/local_file.dart';
import 'package:file_selector_platform_interface/file_selector_platform_interface.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

final class _Picker extends FileSelectorPlatform {
  XFile? chosen;
  int asked = 0;

  @override
  Future<XFile?> openFile({List<XTypeGroup>? acceptedTypeGroups, String? initialDirectory, String? confirmButtonText}) async {
    asked++;
    return chosen;
  }
}

/// What was clicked: a widget of the test's view.
Future<BuildContext> _clicked(WidgetTester tester) async {
  late BuildContext clicked;
  await tester.pumpWidget(Builder(builder: (context) {
    clicked = context;
    return const SizedBox();
  }));
  return clicked;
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

  testWidgets('the file the person chose is handed on with its name and its bytes, and base64 is what a control method carries', (tester) async {
    final bytes = Uint8List.fromList([0x30, 0x82, 0x01, 0xFF, 0x00, 0x80]);
    final folder = Directory.systemTemp.createTempSync('certs');
    addTearDown(() => folder.deleteSync(recursive: true));
    final chosen = File('${folder.path}/office.p12')..writeAsBytesSync(bytes);
    picker.chosen = XFile(chosen.path);
    final clicked = await _clicked(tester);
    final file = await tester.runAsync(() => pickLocalFile(clicked));
    expect(picker.asked, 1);
    expect(file?.name, 'office.p12');
    expect(file?.bytes, bytes);
    expect(fileValue(file!), base64Encode(bytes));
  });

  testWidgets('a person who chose nothing gives nothing', (tester) async {
    expect(await pickLocalFile(await _clicked(tester)), isNull);
    expect(picker.asked, 1);
  });

  test('a size is said in words', () {
    expect(fileSize(0), '0 B');
    expect(fileSize(812), '812 B');
    expect(fileSize(3482), '3.4 KiB');
    expect(fileSize(1258291), '1.2 MiB');
  });
}
