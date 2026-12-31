import 'dart:io';

import 'package:caney_libmpv/src/libmpv.dart';
import 'package:code_assets/code_assets.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:hooks/hooks.dart';

import '../hook/build.dart' as hook;
import 'choose_test.dart' show fill;

void main() {
  late Directory temp;

  setUp(() => temp = Directory.systemTemp.createTempSync('caney_libmpv_hook'));
  tearDown(() => temp.deleteSync(recursive: true));

  Future<void> run(
    OS os,
    Architecture architecture,
    void Function(BuildInput input, BuildOutput output) check, {
    Map<String, Object> defines = const {'folder': 'own'},
  }) => testBuildHook(
    mainMethod: hook.main,
    check: check,
    extensions: [
      CodeAssetExtension(
        targetArchitecture: architecture,
        targetOS: os,
        linkModePreference: LinkModePreference.dynamic,
      ),
    ],
    userDefines: PackageUserDefines(
      workspacePubspec: PackageUserDefinesSource(
        defines: defines,
        basePath: temp.uri.resolve('pubspec.yaml'),
      ),
    ),
  );

  test('for another system it does nothing', () async {
    // The folder it names is not there: only Windows looks at it.
    await run(OS.linux, Architecture.x64, (input, output) {
      expect(output.assets.encodedAssets, isEmpty);
      expect(output.dependencies, isEmpty);
    });
  });

  test('told to skip, it brings nothing', () async {
    await run(OS.windows, Architecture.arm64, (input, output) {
      expect(output.assets.encodedAssets, isEmpty);
    }, defines: {'skip': true});
  });

  test('a Windows build gets libmpv-2.dll from the named folder', () async {
    fill(Directory('${temp.path}/own'), Processor.arm64, dll: 'own');
    await run(OS.windows, Architecture.arm64, (input, output) {
      final asset = output.assets.code.single;
      expect(asset.file!.pathSegments.last, 'libmpv-2.dll');
      expect(File.fromUri(asset.file!).readAsStringSync(), 'own');
      expect(asset.linkMode, isA<DynamicLoadingBundled>());
      expect(output.dependencies, contains(asset.file));
      final staged = input.outputDirectoryShared.resolve('windows-arm64/');
      expect(File.fromUri(staged.resolve('libmpv.dll.a')).existsSync(), isTrue);
    });
  });
}
