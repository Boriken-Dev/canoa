# Builds libmpv-2.dll on a Windows computer: the build hook runs it with the shell of the llvm-mingw it unpacked into
# WORK/llvm-mingw, and with WORK, DL, HOST (this computer's processor), ARCHES and JOBS set. It fetches the pins, sets
# the tools up in WORK/tools and runs windows.sh. Paths are C:/ paths with no space in them.
set -eu
HERE=$(cd "$(dirname "$0")" && pwd)
. "$HERE/common.sh"

[ -n "${WORK:-}" ] && [ -f "$WORK/.caney-libmpv-work" ] || { echo "windows-host.sh: WORK is not a work folder" >&2; exit 2; }

export TC=$WORK/llvm-mingw
system32=$(echo "${SYSTEMROOT:-$SystemRoot}" | tr '\\' '/')/System32
export CURL="$system32/curl.exe"
tools=$WORK/tools
mkdir -p "$tools/bin"
export PATH="$tools/bin;$TC/bin;$TC/busybox/bin;$system32"

fetch_pins "$DL"

# Python, and meson with what the sources' scripts import.
unzip -q "$DL/$(pin_file python)" 'tools/*' -d "$tools/python"
for name in meson jinja2 markupsafe pkgconf; do
    unpack "$name" "$DL" "$tools/$name"
done
python=$tools/python/tools/python.exe
export PYTHONPATH="$tools/jinja2/src;$tools/markupsafe/src" PYTHONDONTWRITEBYTECODE=1 PYTHONUTF8=1
export MESON="$python $tools/meson/meson.py"

unzip -q -j "$DL/$(pin_file ninja)" ninja.exe -d "$tools/bin"
unzip -q -j "$DL/$(pin_file nasm)" '*/nasm.exe' -d "$tools/bin"
# libxml2's meson.build stops where there is no git to run. This one says no, as git does outside a repository.
printf '@exit /b 1\r\n' > "$tools/bin/git.bat"

# The compiler for this computer's own programs: meson's and FFmpeg's helpers run as the build goes.
export HOSTCC=$HOST-w64-mingw32-clang HOSTCXX=$HOST-w64-mingw32-clang++

cat > "$tools/native.ini" <<INI
[binaries]
c = '$HOSTCC'
cpp = '$HOSTCXX'
ar = 'llvm-ar'
INI
export NATIVE_FILE=$tools/native.ini

$MESON setup "$tools/build" "$tools/pkgconf" --native-file "$NATIVE_FILE" --buildtype release \
    --default-library static -Dtests=disabled
ninja -C "$tools/build" -j "$JOBS" pkgconf.exe
cp "$tools/build/pkgconf.exe" "$tools/bin/pkg-config.exe"

exec sh "$HERE/windows.sh"
