#!/bin/sh
# Builds libmpv-2.dll for Windows, with no network once the pins are there. In the image of Containerfile it runs as
# `build.sh` calls it, everything under /work; on Windows as `windows-host.sh` calls it, with WORK, TC and the tools named
# in the environment. Paths a compiler writes into its output say /work either way.
set -eu
HERE=$(cd "$(dirname "$0")" && pwd)
. "$HERE/common.sh"

WORK=${WORK:-/work}
DL=${DL:-$WORK/dl}
export TC=${TC:-/opt/llvm-mingw}
HOSTCC=${HOSTCC:-gcc}
MESON=${MESON:-meson}
[ -f "$WORK/.caney-libmpv-work" ] || { echo "windows.sh: $WORK is not a work folder of this recipe" >&2; exit 2; }
export LC_ALL=C.UTF-8 TZ=UTC SOURCE_DATE_EPOCH=1797724800
umask 022
ARCHES=${ARCHES:-x86_64 aarch64}
JOBS=${JOBS:-$(nproc)}
SRC=$WORK/src
OUT=$WORK/out
# On Windows the PATH is windows-host.sh's to set: its entries are split by `;` there.
[ -n "${HOST:-}" ] || export PATH="$TC/bin:$PATH"

rm -rf "$WORK/src" "$WORK/build" "$WORK/prefix" "$WORK/out"
mkdir -p "$SRC" "$OUT"
check_pins "$DL"
[ -f "$TC/LICENSE.TXT" ] || unpack llvm-mingw "$DL" "$TC"
for name in mpv ffmpeg libplacebo fast_float vulkan-headers libass freetype harfbuzz fribidi dav1d libxml2 zlib; do
    unpack "$name" "$DL" "$SRC/$name"
done
# libplacebo's release archive leaves its submodules out.
cp -R "$SRC/fast_float/." "$SRC/libplacebo/3rdparty/fast_float"
cp -R "$SRC/vulkan-headers/." "$SRC/libplacebo/3rdparty/Vulkan-Headers"

# meson build of one source into the prefix; every optional feature off unless named.
mbuild() { # name, options...
    name=$1
    shift
    $MESON setup "$B/$name" "$SRC/$name" --cross-file "$B/cross.ini" ${NATIVE_FILE:+--native-file "$NATIVE_FILE"} \
        --prefix "$P" --libdir lib --buildtype release --wrap-mode nofallback -Dauto_features=disabled "$@"
    neutral "$B/$name/config.h"
    ninja -C "$B/$name" -j "$JOBS" install
}

# A configuration header is compiled into the library: it says /work, not where this computer built, and ends lines with LF.
neutral() { # header
    [ ! -f "$1" ] || sed -i -e 's/\r$//' -e "s|$WORK/|/work/|g" "$1"
}

build_arch() { # x86_64 or aarch64
    arch=$1
    triple=$arch-w64-mingw32
    P=$WORK/prefix/$arch
    B=$WORK/build/$arch
    export PKG_CONFIG_LIBDIR="$P/lib/pkgconfig" PKG_CONFIG_PATH=
    mkdir -p "$B" "$P/lib/pkgconfig" "$P/include/EGL" "$P/include/KHR"

    for header in egl.h eglext.h eglext_angle.h eglplatform.h; do
        cp "$DL/angle-$header" "$P/include/EGL/$header"
    done
    cp "$DL/khr-khrplatform.h" "$P/include/KHR/khrplatform.h"

    cat > "$B/cross.ini" <<EOF
[binaries]
c = '$triple-clang'
cpp = '$triple-clang++'
ar = '$triple-llvm-ar'
strip = '$triple-strip'
windres = '$triple-windres'
nasm = 'nasm'
pkg-config = 'pkg-config'

[built-in options]
c_args = ['-I$P/include', '-ffile-prefix-map=$WORK/=']
cpp_args = ['-I$P/include', '-ffile-prefix-map=$WORK/=']
c_link_args = ['-L$P/lib', '-static']
cpp_link_args = ['-L$P/lib', '-static']

[properties]
pkg_config_libdir = '$P/lib/pkgconfig'
needs_exe_wrapper = true

[host_machine]
system = 'windows'
cpu_family = '$arch'
cpu = '$arch'
endian = 'little'
EOF

    cp -R "$SRC/zlib" "$B/zlib"
    make -C "$B/zlib" -f win32/Makefile.gcc -j "$JOBS" PREFIX="$triple-" CC="$triple-clang" AR="$triple-llvm-ar" \
        RC="$triple-windres" CFLAGS="-O2 -ffile-prefix-map=$WORK/=" libz.a
    cp "$B/zlib/libz.a" "$P/lib/"
    cp "$B/zlib/zlib.h" "$B/zlib/zconf.h" "$P/include/"
    printf 'Name: zlib\nDescription: zlib\nVersion: %s\nLibs: -L%s/lib -lz\nCflags: -I%s/include\n' \
        "$(pins | awk '$1 == "zlib" { print $2 }')" "$P" "$P" > "$P/lib/pkgconfig/zlib.pc"

    mbuild libxml2 -Ddefault_library=static -Dminimum=true -Dthreads=enabled
    mbuild dav1d -Ddefault_library=static -Denable_tools=false -Denable_examples=false -Denable_tests=false
    mbuild freetype -Ddefault_library=static -Dzlib=system -Dharfbuzz=disabled
    mbuild fribidi -Ddefault_library=static -Ddocs=false -Dtests=false -Dbin=false
    mbuild harfbuzz -Ddefault_library=static -Dfreetype=enabled -Dsubset=disabled -Draster=disabled \
        -Dvector=disabled -Dgpu=disabled -Dtests=disabled -Dutilities=disabled
    mbuild libass -Ddefault_library=static -Ddirectwrite=enabled -Dasm=enabled
    mbuild libplacebo -Ddefault_library=static -Ddemos=false -Ddovi=enabled

    build_ffmpeg
    build_mpv
}

build_ffmpeg() {
    hwaccels=
    for codec in h264 hevc vp9 av1 mpeg2 vc1 wmv3; do
        hwaccels=$hwaccels,${codec}_d3d11va,${codec}_d3d11va2,${codec}_dxva2
    done
    mkdir -p "$B/ffmpeg"
    (
        cd "$B/ffmpeg"
        # shellcheck disable=SC2046
        ../../../src/ffmpeg/configure --prefix="$P" --arch="$arch" --target-os=mingw32 --enable-cross-compile \
            --cross-prefix="$triple-" --cc="$triple-clang" --cxx="$triple-clang++" --host-cc="$HOSTCC" \
            --nm="$triple-llvm-nm" --ar="$triple-llvm-ar" --ranlib="$triple-llvm-ranlib" \
            --pkg-config=pkg-config --pkg-config-flags=--static \
            --extra-cflags="-ffile-prefix-map=$WORK/= -I$P/include -DLIBXML_STATIC" \
            --extra-ldflags="-L$P/lib -static" \
            $(grep -Ev '^[[:space:]]*(#|$)' "$HERE/ffmpeg.options") \
            --enable-schannel --enable-w32threads --enable-d3d11va --enable-dxva2 \
            --enable-hwaccel="${hwaccels#,}" > configure.out 2>&1 || { cat configure.out ffbuild/config.log | tail -n 60 >&2; exit 1; }
        cat configure.out
        if grep -i 'did not match' configure.out; then echo "windows.sh: ffmpeg.options names what FFmpeg has not" >&2; exit 1; fi
        neutral config.h
        make -j "$JOBS" install
    )
}

build_mpv() {
    # --verbose makes lld name every input it reads, which licences.sh takes from the log.
    mbuild mpv -Ddefault_library=shared -Dprefer_static=true -Dgpl=false -Dlibmpv=true -Dcplayer=false \
        -Dbuild-date=false -Dwasapi=enabled -Dzlib=enabled -Dwin32-threads=enabled -Dvector=enabled \
        -Dgl=enabled -Dplain-gl=enabled -Dgl-win32=enabled -Degl-angle=enabled \
        -Dd3d-hwaccel=enabled -Dd3d9-hwaccel=enabled \
        "-Dc_link_args=['-L$P/lib', '-static', '-lc++', '-Wl,--no-insert-timestamp', '-Wl,--verbose']" \
        > "$B/mpv.log" 2>&1 || { grep -v '^ld\.lld: ' "$B/mpv.log" | tail -n 80 >&2; exit 1; }
    grep -v '^ld\.lld: ' "$B/mpv.log"

    out=$OUT/windows-$arch
    mkdir -p "$out/include/mpv"
    cp "$P/bin/libmpv-2.dll" "$P/lib/libmpv.dll.a" "$out/"
    cp "$P"/include/mpv/*.h "$out/include/mpv/"
    "$triple-strip" --strip-all "$out/libmpv-2.dll"
}

for arch in $ARCHES; do
    build_arch "$arch"
done

ARCHES="$ARCHES" sh "$HERE/licences.sh" windows
(cd "$OUT" && find . -type f ! -name SHA256SUMS | sed 's|^\./||' | sort | xargs sha256sum > SHA256SUMS)
cat "$OUT/SHA256SUMS"
