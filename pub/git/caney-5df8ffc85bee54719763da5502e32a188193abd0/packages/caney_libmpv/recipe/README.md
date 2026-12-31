# The recipe of caney_libmpv

A small libmpv built from pinned sources: the LGPL library alone, which plays what a player of http needs and hands its
picture to `media_kit_video`. Windows x86-64 and Arm64 are built on a Windows computer, by the package's build hook, or
in a container on Linux; macOS has a script.

## Build on Windows

The build hook does it (`../AGENTS.md`). It needs Windows' own `curl.exe` and `tar.exe` and nothing installed. The
llvm-mingw of `pins.windows` holds the compiler, a shell (busybox), GNU make and a Python; that Python has no zlib,
so meson runs on one of its own, pinned too, as are ninja, nasm and pkgconf, which is built. `windows-host.sh` sets
these up and runs `windows.sh`, the same script the container runs. A path the tools cannot take (a space or a letter outside
ASCII) makes the build work in a folder at the drive's root instead.

## Build in a container

On Linux with Podman or Docker, about 2 GB free; both processors take about 5 minutes on 16 cores:

```sh
sh build.sh /path/to/work                 # image, fetch, windows
sh build.sh /path/to/work windows         # again, with no network
```

To use the result in an app, name `work/out` as the package's `folder` (`../AGENTS.md`).

The work folder must be empty or one this script made. `CONTAINER_ENGINE`, `CONTAINER_ARGS`, `JOBS` and `ARCHES` change
how it runs. The result is `work/out`:

| | |
| --- | --- |
| `windows-x86_64/`, `windows-aarch64/` | `libmpv-2.dll` (stripped), `libmpv.dll.a` (import library, MSVC links it too), `include/mpv/` |
| `LIBRARIES.md`, `licenses/` | every library linked in, and the texts an app hands on |
| `notices/` | the same texts, one file a library, for `dart run caney:notices --texts` |
| `BUILD.txt` | the compiler, FFmpeg's and mpv's configuration, the DLLs each needs |
| `SHA256SUMS` | of every file above |

The build fails when mpv or FFmpeg says GPL or nonfree of itself, when the link holds a library that `pins` does not
name, or when a DLL asks for one that is not in `windows-dlls`.

Two builds in the container from two empty work folders give the same `SHA256SUMS`. That was compared on one computer;
the image takes its packages from a dated snapshot of Debian, so a build elsewhere needs that snapshot to still be served.
A build on Windows gives other bytes: another computer's compiler builds it.

`libmpv-2.dll` is 19.3 MB for x86-64 and 14.0 MB for Arm64.

## What it holds

mpv with `-Dgpl=false`; FFmpeg as `ffmpeg.options` lists it, with nothing autodetected and no encoder; libplacebo,
libass, FreeType, HarfBuzz, FriBidi, dav1d, libxml2 (DASH), zlib. No Lua, JavaScript, youtube-dl, discs, archives,
VapourSynth, capture or libcurl.

- **Reads** http and https: files, HLS, DASH, MPEG-TS (also endless), MP4, Matroska, WebM, Ogg, FLAC, MP3, AAC, WAV.
  FFmpeg has no `file` protocol, so no list can name the disk; mpv still opens a local file itself.
- **Decodes** with D3D11VA or DXVA2 where the chip can, else in software (AV1 by dav1d). mpv's `hwdec-codecs` leaves
  MPEG-2 and MPEG-4 in software unless told otherwise.
- **Draws** through `mpv_render_context`: OpenGL through ANGLE, or software. It opens no window of its own and has no
  Direct3D or Vulkan output. With `hwdec=auto` a D3D11 picture goes to ANGLE without a copy. DXVA2's way into ANGLE
  failed on the one graphics chip tried (Adreno X2); `dxva2-copy` works there.
- **Has no scripts**, so the options that go with them (`load-scripts`, `osc`) are not found.
- **Headers** (`http-header-fields`) go wherever an address leads: across a redirect and to a list's pieces at another
  origin.
- **https** is checked against the system's store: Schannel on Windows, Secure Transport on macOS (deprecated by
  Apple, TLS 1.2 at most, and the only Apple backend FFmpeg has). No list of authorities ships. mpv's `tls-verify`
  is on by default; set it anyway and read it back.

## What an app ships beside it

`media_kit_video` (read at 2.0.1) makes an OpenGL ES context with ANGLE and renders into it, or renders in software
when that fails. libmpv loads `libEGL.dll` by name when a picture is to be taken from the graphics chip; it does not
link it. libmpv itself needs no C++ runtime: libc++ is linked in, and the C runtime is Windows' own UCRT.

The package brings ANGLE (`../windows/CMakeLists.txt`) from the archive `media_kit_libs_windows_video` takes it from,
`alexmercerind/flutter-windows-ANGLE-OpenGL-ES` v1.0.1. It holds:

| file | whose | licence |
| --- | --- | --- |
| `libEGL.dll`, `libGLESv2.dll` | ANGLE (Google) | BSD-3-Clause |
| `d3dcompiler_47.dll` | Microsoft | Windows SDK redistributable terms |
| `vk_swiftshader.dll` | SwiftShader (Google) | Apache-2.0 |
| `vulkan-1.dll` | Vulkan loader (Khronos) | Apache-2.0 |
| `zlib.dll` | zlib | Zlib |

The package ships the first two rows alone: neither ANGLE DLL imports the others. The archive is **x86-64 only**, and
there is no ANGLE here for Arm64. (Its `zlib.dll` is a debug build, which asks for `VCRUNTIME140D.dll` and
`ucrtbased.dll`.)

## Raise a version

1. Change its line in `pins`, or in `pins.windows` for a tool of the build on Windows: version, address, SHA-256
   (compare with the publisher's where one is given).
2. Build twice from two empty work folders and compare `SHA256SUMS`.
3. A library that is new in the link needs a line of its own, or the build stops at the licence check.

The base image and Debian's snapshot date are in `Containerfile`. Changes to a source go in `patches/<name>-*.patch`,
each beginning with a line saying why.

## Sources

The LGPL asks whoever hands out the DLL to offer its sources: keep them with this folder. A build in the container keeps
them in `work/dl`, a build on Windows in `%LOCALAPPDATA%\caney\libmpv\dl`.

## macOS

`sh macos.sh WORK` on a Mac makes `macos-universal/libmpv.2.dylib` from the same pins. It has not been run. Its tools
(Xcode, meson, ninja, nasm, pkg-config) are the Mac's own. `media_kit` on macOS links a framework named `Mpv`
(`Mpv.xcframework`); wrapping the library into one is not written.
