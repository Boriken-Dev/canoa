import 'dart:io';

import 'package:caney_libmpv/src/libmpv.dart';
import 'package:caney_libmpv/src/windows_build.dart';
import 'package:code_assets/code_assets.dart';
import 'package:hooks/hooks.dart';

/// Puts libmpv-2.dll beside a Windows app: from the folder the app names, else from the person's cache, else built.
///
/// An app says in its pubspec, under `hooks: user_defines: caney_libmpv:`, `folder:` a folder of its own (laid out as
/// the recipe's `out`, relative to the pubspec), `jobs:` how many compile jobs a build may run at once, and `skip: true`
/// to bring no libmpv at all, for tests that play nothing.
void main(List<String> args) async {
  await build(args, (input, output) async {
    if (!input.config.buildCodeAssets) return;
    final code = input.config.code;
    if (code.targetOS != OS.windows || input.userDefines['skip'] == true) {
      return;
    }
    final processor = switch (code.targetArchitecture) {
      Architecture.x64 => Processor.x64,
      Architecture.arm64 => Processor.arm64,
      _ => null,
    };
    if (processor == null) return;

    final recipe = Directory.fromUri(input.packageRoot.resolve('recipe/'));
    final named = input.userDefines.path('folder');
    final jobs = input.userDefines['jobs'];
    try {
      final local = Platform.environment['LOCALAPPDATA'];
      // Neither is used without it: a named folder needs no cache, and nothing is built.
      final all = '$local\\caney\\libmpv';
      final of = '$all\\${recipeHash(recipe)}';
      final chosen = await chooseLibmpv(
        processor: processor,
        named: named == null ? null : Directory.fromUri(named),
        cache: local == null ? null : Directory(of),
        say: stderr.writeln,
        build: (work) async => buildOnWindows(
          work: work,
          recipe: recipe,
          downloads: Directory('$all\\dl'),
          log: File('$of\\${processor.recipeName}.log'),
          processor: processor,
          host: await computerProcessor(),
          jobs: jobs is int ? jobs : Platform.numberOfProcessors,
        ),
      );

      stage(
        chosen,
        Directory.fromUri(
          input.outputDirectoryShared.resolve('${processor.flutterName}/'),
        ),
      );
      stageNotices(
        chosen,
        Directory.fromUri(input.outputDirectoryShared.resolve('notices/')),
      );
      output.assets.code.add(
        CodeAsset(
          package: input.packageName,
          name: 'libmpv-2.dll',
          linkMode: DynamicLoadingBundled(),
          file: chosen.library.uri,
        ),
      );
      output.dependencies.addAll([
        for (final file in chosen.files) file.uri,
        for (final file in recipeFiles(recipe)) file.uri,
      ]);
    } on CannotBuild catch (e) {
      throw BuildError(message: e.message);
    }
  });
}
