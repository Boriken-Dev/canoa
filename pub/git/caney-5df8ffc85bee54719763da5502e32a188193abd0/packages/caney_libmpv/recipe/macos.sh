#!/bin/sh
# Builds a universal libmpv.2.dylib (arm64 and x86-64) on a Mac, from the same pins as Windows. NOT YET RUN.
#
#   sh macos.sh WORK
#
# Needs Xcode, and meson, ninja, nasm and pkg-config on PATH: these and the compiler are the Mac's own, not pinned.
# TLS is Apple's Secure Transport, which checks against the system's trust store. Apple deprecates it and it stops at
# TLS 1.2; FFmpeg has no backend for Network.framework, its successor.
set -eu
HERE=$(cd "$(dirname "$0")" && pwd)
. "$HERE/common.sh"

[ "$(uname -s)" = Darwin ] || { echo "macos.sh: runs on a Mac" >&2; exit 2; }
[ $# -eq 1 ] || { echo "usage: sh macos.sh WORK" >&2; exit 2; }
mkdir -p "$1"
WORK=$(cd "$1" && pwd)
# The build empties folders inside WORK: it takes only one that is empty or was its own.
if [ ! -f "$WORK/.caney-libmpv-work" ]; then
    [ -z "$(ls -A "$WORK")" ] || { echo "macos.sh: $WORK is not empty and not a work folder of this script" >&2; exit 2; }
    : > "$WORK/.caney-libmpv-work"
fi

export LC_ALL=C TZ=UTC SOURCE_DATE_EPOCH=1797724800
MIN=12.0 # the oldest macOS media_kit_video builds for
ARCHES="arm64 x86_64"
JOBS=${JOBS:-$(sysctl -n hw.ncpu)}
SRC=$WORK/src
OUT=$WORK/out
command -v sha256sum > /dev/null || sha256sum() { shasum -a 256 "$@"; }
# The toolchain and ANGLE's headers are Windows'.
pins() { grep -Ev '^[[:space:]]*(#|$)' "$PINS" | awk '$3 == "linked" || $1 == "vulkan-headers"'; }

rm -rf "${WORK:?}/src" "${WORK:?}/build" "${WORK:?}/prefix" "${WORK:?}/out"
mkdir -p "$WORK/dl" "$SRC" "$OUT"
fetch_pins "$WORK/dl"
for name in $(pins | awk '{ print $1 }'); do
    unpack "$name" "$WORK/dl" "$SRC/$name"
done
cp -R "$SRC/fast_float/." "$SRC/libplacebo/3rdparty/fast_float"
cp -R "$SRC/vulkan-headers/." "$SRC/libplacebo/3rdparty/Vulkan-Headers"

mbuild() { # name, options...
    name=$1
    shift
    meson setup "$B/$name" "$SRC/$name" --cross-file "$B/cross.ini" --prefix "$P" --libdir lib \
        --buildtype release --wrap-mode nofallback -Dauto_features=disabled "$@"
    ninja -C "$B/$name" -j "$JOBS" install
}

for arch in $ARCHES; do
    P=$WORK/prefix/$arch
    B=$WORK/build/$arch
    family=x86_64
    [ "$arch" = x86_64 ] || family=aarch64
    export PKG_CONFIG_LIBDIR="$P/lib/pkgconfig" PKG_CONFIG_PATH=
    mkdir -p "$B" "$P/lib/pkgconfig" "$P/include"
    flags="-arch $arch -mmacosx-version-min=$MIN"

    cat > "$B/cross.ini" <<EOF
[binaries]
c = ['clang', '-arch', '$arch']
cpp = ['clang++', '-arch', '$arch']
objc = ['clang', '-arch', '$arch']
ar = 'ar'
strip = 'strip'
nasm = 'nasm'
pkg-config = 'pkg-config'

[built-in options]
c_args = ['-mmacosx-version-min=$MIN', '-I$P/include', '-ffile-prefix-map=$WORK/=']
cpp_args = ['-mmacosx-version-min=$MIN', '-I$P/include', '-ffile-prefix-map=$WORK/=']
objc_args = ['-mmacosx-version-min=$MIN', '-I$P/include', '-ffile-prefix-map=$WORK/=']
c_link_args = ['-mmacosx-version-min=$MIN', '-L$P/lib']
cpp_link_args = ['-mmacosx-version-min=$MIN', '-L$P/lib']
objc_link_args = ['-mmacosx-version-min=$MIN', '-L$P/lib']

[properties]
pkg_config_libdir = '$P/lib/pkgconfig'

[host_machine]
system = 'darwin'
cpu_family = '$family'
cpu = '$family'
endian = 'little'
EOF

    cp -R "$SRC/zlib" "$B/zlib"
    (cd "$B/zlib" && CC="clang $flags" ./configure --static --prefix="$P" && make -j "$JOBS" install)

    mbuild libxml2 -Ddefault_library=static -Dminimum=true -Dthreads=enabled
    mbuild dav1d -Ddefault_library=static -Denable_tools=false -Denable_examples=false -Denable_tests=false
    mbuild freetype -Ddefault_library=static -Dzlib=system -Dharfbuzz=disabled
    mbuild fribidi -Ddefault_library=static -Ddocs=false -Dtests=false -Dbin=false
    mbuild harfbuzz -Ddefault_library=static -Dfreetype=enabled -Dsubset=disabled -Draster=disabled \
        -Dvector=disabled -Dgpu=disabled -Dtests=disabled -Dutilities=disabled
    mbuild libass -Ddefault_library=static -Dcoretext=enabled -Dasm=enabled
    mbuild libplacebo -Ddefault_library=static -Ddemos=false -Ddovi=enabled

    hwaccels=
    for codec in h264 hevc vp9 av1 mpeg2 mpeg4; do
        hwaccels=$hwaccels,${codec}_videotoolbox
    done
    mkdir -p "$B/ffmpeg"
    (
        cd "$B/ffmpeg"
        # shellcheck disable=SC2046
        ../../../src/ffmpeg/configure --prefix="$P" --arch="$arch" --target-os=darwin --enable-cross-compile \
            --cc="clang -arch $arch" --cxx="clang++ -arch $arch" --host-cc=clang \
            --pkg-config=pkg-config --pkg-config-flags=--static \
            --extra-cflags="-mmacosx-version-min=$MIN -ffile-prefix-map=$WORK/= -I$P/include" \
            --extra-ldflags="-mmacosx-version-min=$MIN -L$P/lib" \
            $(grep -Ev '^[[:space:]]*(#|$)' "$HERE/ffmpeg.options") \
            --enable-securetransport --enable-pthreads --enable-videotoolbox \
            --enable-hwaccel="${hwaccels#,}" > configure.out
        cat configure.out
        if grep -i 'did not match' configure.out; then echo "macos.sh: ffmpeg.options names what FFmpeg has not" >&2; exit 1; fi
        make -j "$JOBS" install
    )

    mbuild mpv -Ddefault_library=shared -Dprefer_static=true -Dgpl=false -Dlibmpv=true -Dcplayer=false \
        -Dbuild-date=false -Dzlib=enabled -Dcocoa=enabled -Dswift-build=disabled -Dcoreaudio=enabled \
        -Dgl=enabled -Dplain-gl=enabled -Dgl-cocoa=enabled -Dvideotoolbox-gl=enabled \
        "-Dc_link_args=['-mmacosx-version-min=$MIN', '-L$P/lib', '-lc++', '-Wl,-map,$B/libmpv.map']"
done

ARCHES="$ARCHES" WORK="$WORK" sh "$HERE/licences.sh" macos

mkdir -p "$OUT/macos-universal/include/mpv"
cp "$WORK"/prefix/arm64/include/mpv/*.h "$OUT/macos-universal/include/mpv/"
universal=$OUT/macos-universal/libmpv.2.dylib
lipo -create "$WORK/prefix/arm64/lib/libmpv.2.dylib" "$WORK/prefix/x86_64/lib/libmpv.2.dylib" -output "$universal"
install_name_tool -id @rpath/libmpv.2.dylib "$universal"
strip -x "$universal"
codesign --force --sign - "$universal" # an ad-hoc signature; the app signs it again as its own
(cd "$OUT" && find . -type f ! -name SHA256SUMS | sed 's|^\./||' | sort | tr '\n' '\0' | xargs -0 shasum -a 256 > SHA256SUMS)
cat "$OUT/SHA256SUMS"
