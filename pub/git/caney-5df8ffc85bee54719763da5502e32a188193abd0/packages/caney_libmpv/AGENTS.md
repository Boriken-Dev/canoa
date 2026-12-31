# caney_libmpv

libmpv for a Windows app that plays with `media_kit`, x86-64 or Arm64. No binary is published: the app's build makes
`libmpv-2.dll` from pinned sources where the computer has none yet, and takes it from the computer's cache after that.

## Use it

Name it in the app's pubspec **in place of** `media_kit_libs_windows_video` (an app that takes `media_kit_libs_video`
names the libs of its other systems one by one instead):

```yaml
dependencies:
  media_kit: ^1.2.6
  media_kit_video: ^1.3.1
  caney_libmpv:
    git: { url: https://github.com/Boriken-Dev/caney.git, path: packages/caney_libmpv, ref: <commit> }
```

There is no Dart to call. A build hook (`hook/build.dart`) puts `libmpv-2.dll` beside the app's exe, where `media_kit`
opens it; a small plugin gives `media_kit_video` the headers, the import library and ANGLE it links with. For another
system both do nothing. A `flutter run` or `flutter test` on Windows runs the hook too.

The app's `windows/CMakeLists.txt` has to install native assets (`NATIVE_ASSETS_DIR`), as Flutter's template has done
since Flutter 3.24; an older one needs that block from a new app.

## Where the library comes from

The first that has it:

1. **A folder the app names.** It is laid out as the recipe's `out` folder: `windows-x86_64/` or `windows-aarch64/` with
   `libmpv-2.dll`, `libmpv.dll.a` and `include/mpv/`, beside `licenses/` and `notices/`. A folder that lacks a file
   stops the build.
2. **The computer's cache**, `%LOCALAPPDATA%\caney\libmpv\<hash of the recipe>\<processor>`, one for every project.
   A build works beside it; what a build that was stopped left there is taken away by a later one, half a day on.
3. **A build** (`recipe/`), which says so in one line and puts the result in the cache: once a computer and recipe.
   A folder comes into the cache whole or not at all, and two builds at once do not spoil it.

```yaml
hooks:
  user_defines:
    caney_libmpv:
      folder: third_party/libmpv   # relative to this pubspec; `recipe/build.sh` in a container makes one
      jobs: 6                      # compile jobs at once; default: one a processor
      skip: true                   # no libmpv at all: for a pubspec whose tests play nothing
```

## What a build needs

Windows 10 1803 or later (`curl.exe` and `tar.exe`), the network, and about 2 GB free under `%LOCALAPPDATA%`. Nothing
installed: the compiler, the shell, make and the other tools are pinned downloads (`recipe/pins.windows`), those of the
computer's own processor, also where an x64 Flutter runs on Arm64. Where the cache's path is too long, or holds a space
or a letter outside ASCII, the build works in a folder at the drive's root, `C:\clm<digits>`, and takes it away after.
About 250 MB of downloads stay in `%LOCALAPPDATA%\caney\libmpv\dl`, and are used again. A build that fails leaves its
log at `...\<hash>\<processor>.log` and says its last lines.

A build on Linux in a container (`recipe/README.md`) gives a folder to name, for a computer that cannot build.

## Arm64: sound, no picture

`media_kit_video` draws through ANGLE, and there is no ANGLE here for Arm64: an Arm64 build gets `libmpv-2.dll`, and
`media_kit_video` builds without its video output, saying at configure time that no `media_kit_libs_***` was found. A
`VideoController` there logs a `MissingPluginException` and shows nothing; the player goes on. x86-64 gets ANGLE
(`libEGL.dll`, `libGLESv2.dll`, `d3dcompiler_47.dll`), fetched as the app's CMake is configured, from the archive and
release `media_kit_libs_windows_video` uses, held to its SHA-256.

## What an app that ships the DLL hands on

`libmpv-2.dll` is under the LGPL 2.1 or later; what is inside it is in `LIBRARIES.md` (each library's version, licence,
source address and SHA-256), and the texts in `licenses/`. An app:

- shows or ships those texts and says where the sources are;
- keeps the DLL a file of its own, so that it can be replaced;
- says in its documentation that it uses the work of the FreeType Project and of the Independent JPEG Group;
- offers the sources of what it ships: the archives in `%LOCALAPPDATA%\caney\libmpv\dl`, with the recipe.

`notices/` holds the same texts one file a library, and `LIBRARIES.md` as `libmpv.txt`. The hook lays it in the app
after a Windows build, so the app's licence page can take it in:

```sh
dart run caney:notices --texts .dart_tool/hooks_runner/shared/caney_libmpv/build/notices
```

`.dart_tool` is at the workspace's root for an app of a pub workspace. Copy the folder into the app and name the copy
where `--check` runs on a computer that has not built for Windows.

On x86-64 the app also ships ANGLE, under [its BSD-3-Clause licence](https://github.com/google/angle/blob/main/LICENSE),
and Microsoft's `d3dcompiler_47.dll`, under the Windows SDK's terms for redistributable files.
