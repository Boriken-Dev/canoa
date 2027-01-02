#!/bin/sh
# Run by windows.sh or macos.sh when the libraries stand:  sh licences.sh windows|macos
# It fails when mpv or FFmpeg says GPL or nonfree of itself, when the link holds a library that no pin names, or when
# the result asks for a library that is not the system's. Then it writes LIBRARIES.md and licenses/ beside them.
set -eu
HERE=$(cd "$(dirname "$0")" && pwd)
. "$HERE/common.sh"
export LC_ALL=C
system=$1
WORK=${WORK:-/work}
OUT=$WORK/out
fail() { echo "licences.sh: $*" >&2; exit 1; }

case $system in
    windows)
        TC=${TC:-/opt/llvm-mingw}
        [ -n "${HOST:-}" ] || export PATH="$TC/bin:$PATH"
        STRINGS=llvm-strings
        ;;
    macos) STRINGS=strings ;;
    *) fail "no system '$system'" ;;
esac

# The inputs of one link, a path a line, as the linker itself names them.
linked_inputs() { # build folder
    if [ "$system" = windows ]; then
        # lld's --verbose names an object or an opened archive by its path, and a member it took as
        # "archive(member)" by the archive's file name alone: every path of that name counts.
        tr -d '\r' < "$1/mpv.log" | sed -n 's/^ld\.lld: Reading //p' | awk '
            /\.a$/ { name = $0; sub(/.*\//, "", name); if (!seen[$0]++) at[name] = at[name] $0 "\n"; next }
            /\)$/ { sub(/\(.*/, ""); used[$0] = 1; next }
            { print }
            END { for (name in used) if (name in at) printf "%s", at[name]; else print name }'
    else
        # ld64's map: "[ n] path", an archive's member in brackets after it.
        sed -n '/^# Object files:/,/^# Sections:/s/^\[ *[0-9]*\] \(\/.*\)$/\1/p' "$1/libmpv.map" |
            sed 's/\(\.a\)[[(].*/\1/'
    fi | tr '\\' '/' | sort -u
}

check_input() { # input, prefix
    case $1 in
        "$2"/lib/*)
            pins | awk '$3 == "linked" && $7 != "-" { print $7 }' | tr ',' '\n' | grep -qxF "$(basename "$1")" ||
                fail "$1 is linked in and no pin names it" ;;
        *)
            if [ "$system" = windows ]; then
                case $1 in
                    "$TC"/*) ;;                             # the compiler's runtime, listed below with it
                    *.p/*.obj | *.rc_mpv.o) ;;              # mpv's own objects and its resource
                    *) fail "$1 is linked in from a place no pin accounts for" ;;
                esac
            else
                case $1 in
                    *.tbd | /Library/Developer/* | */Xcode*.app/*) ;; # the system's and Xcode's runtime
                    "$WORK"/build/*/mpv/*) ;;               # mpv's own objects
                    *) fail "$1 is linked in from a place no pin accounts for" ;;
                esac
            fi ;;
    esac
}

check_imports() { # binary, list to write
    if [ "$system" = windows ]; then
        llvm-readobj --coff-imports "$1" | tr -d '\r' | sed -n 's/^ *Name: //p' | tr 'A-Z' 'a-z' | sort -u > "$2"
        while read -r imported; do
            case $imported in
                api-ms-win-crt-*-l1-1-0.dll) ;;
                *) grep -qxF "$imported" "$HERE/windows-dlls" || fail "needs $imported, not in windows-dlls" ;;
            esac
        done < "$2"
    else
        otool -L "$1" | sed -n 's/^\t\([^ ]*\) .*/\1/p' | sort -u > "$2"
        while read -r imported; do
            case $imported in
                /usr/lib/* | /System/Library/* | */libmpv.2.dylib) ;;
                *) fail "needs $imported, which is not the system's" ;;
            esac
        done < "$2"
    fi
}

for arch in $ARCHES; do
    build=$WORK/build/$arch
    prefix=$WORK/prefix/$arch
    if [ "$system" = windows ]; then binary=$OUT/windows-$arch/libmpv-2.dll; else binary=$prefix/lib/libmpv.2.dylib; fi

    for key in CONFIG_GPL CONFIG_NONFREE CONFIG_VERSION3; do
        grep -qx "#define $key 0" "$build/ffmpeg/config.h" || fail "$arch: FFmpeg was configured with $key"
    done
    grep -qx '#define HAVE_GPL 0' "$build/mpv/config.h" || fail "$arch: mpv was configured with gpl"

    # What the built file says of itself.
    "$STRINGS" "$binary" > "$build/strings"
    said=$(grep -oE 'lib[a-z]+ license: .*' "$build/strings" | sort -u)
    [ -n "$said" ] || fail "$arch: the library holds no licence line of FFmpeg's"
    if echo "$said" | grep -v ': LGPL version 2\.1 or later$'; then fail "$arch: FFmpeg says another licence"; fi
    if grep -E '(^|[^L])GPL version|nonfree and unredistributable' "$build/strings"; then fail "$arch: GPL or nonfree in the library"; fi
    features=$(sed -n 's/^#define FULLCONFIG "\(.*\)"$/\1/p' "$build/mpv/config.h")
    grep -qF "List of enabled features: $features" "$build/strings" || fail "$arch: mpv's features are not in the library"
    case " $features " in *" gpl "*) fail "$arch: mpv lists gpl among its features" ;; esac

    linked_inputs "$build" > "$build/linked"
    grep -q '/libavcodec\.a$' "$build/linked" || fail "$arch: the linker's inputs were not read: they do not show FFmpeg"
    while read -r input; do
        check_input "$input" "$prefix"
    done < "$build/linked"

    check_imports "$binary" "$build/imports"
done

# The texts an app hands on with the library.
mkdir -p "$OUT/licenses"
pins | while read -r name _ use _ _ _ _ files; do
    [ "$use" = linked ] || continue
    mkdir -p "$OUT/licenses/$name"
    for file in $(echo "$files" | tr ',' ' '); do
        cp "$WORK/src/$name/$file" "$OUT/licenses/$name/"
    done
done

if [ "$system" = windows ]; then
    mkdir -p "$OUT/licenses/llvm-runtime" "$OUT/licenses/mingw-w64"
    cp "$TC/LICENSE.TXT" "$OUT/licenses/llvm-runtime/"
    cp "$TC"/x86_64-w64-mingw32/share/mingw32/COPYING* "$OUT/licenses/mingw-w64/"
    binary_name=libmpv-2.dll
    compiler=$("$TC/bin/clang" --version | head -n 1)
else
    binary_name=libmpv.2.dylib
    compiler=$(clang --version | head -n 1)
fi

{
    echo "# The libraries inside $binary_name"
    echo
    echo "$binary_name is under the LGPL, version 2.1 or later: mpv is built with \`-Dgpl=false\` and FFmpeg without"
    echo "\`--enable-gpl\`, \`--enable-version3\` and \`--enable-nonfree\`. Everything below is linked into it. Hand on the"
    echo "texts in \`licenses/\`, say where the sources are, and keep the library a file of its own, replaceable."
    echo
    echo "| library | version | licence | source | SHA-256 |"
    echo "| --- | --- | --- | --- | --- |"
    pins | awk '$3 == "linked" { gsub(/-or-later/, " or later", $4); print "| " $1 " | " $2 " | " $4 " | " $6 " | `" $5 "` |" }'
    if [ "$system" = windows ]; then
        # The versions of the runtime are the compiler archive's to say.
        llvm=$(echo "$compiler" | sed -n 's/.*clang version \([0-9.]*\).*/\1/p')
        headers=$TC/generic-w64-mingw32/include
        [ -d "$headers" ] || headers=$TC/include # the archive for Windows keeps them there
        part() { sed -n "s/^#define __MINGW64_VERSION_$1 \([0-9]*\).*/\1/p" "$headers/_mingw_mac.h"; }
        mingw=$(part MAJOR).$(part MINOR).$(part BUGFIX)
        toolchain=$(pins | awk '$1 == "llvm-mingw" { print $6 " | `" $5 "`" }')
        echo "| compiler-rt, libc++, libunwind (in llvm-mingw) | LLVM $llvm | Apache-2.0 WITH LLVM-exception | $toolchain |"
        echo "| mingw-w64 runtime (in llvm-mingw) | $mingw | ZPL-2.1 and permissive terms, \`licenses/mingw-w64/\` | $toolchain |"
        echo "| winpthreads (in llvm-mingw) | $mingw | MIT and BSD-3-Clause, \`licenses/mingw-w64/\` | $toolchain |"
    fi
    echo
    echo "FreeType is taken under the FreeType Licence: an app says in its documentation that it uses the FreeType"
    echo "Project's work (freetype.org). Likewise for the Independent JPEG Group, whose code FFmpeg holds."
    echo
    echo "Patches applied to these sources:"
    found=
    for patch in "$HERE"/patches/*.patch; do
        [ -f "$patch" ] || continue
        echo "- \`$(basename "$patch")\`"
        found=1
    done
    [ -n "$found" ] || echo "- none"
} > "$OUT/LIBRARIES.md"

# The same texts one file a library, flat, for a tool that takes a folder of texts.
mkdir -p "$OUT/notices"
for dir in "$OUT/licenses"/*/; do
    dir=${dir%/}
    for file in "$dir"/*; do
        cat "$file"
        echo
    done > "$OUT/notices/${dir##*/}.txt"
done
cp "$OUT/LIBRARIES.md" "$OUT/notices/libmpv.txt"

{
    echo "$compiler"
    for arch in $ARCHES; do
        echo
        echo "[$arch]"
        sed -n 's/^#define FFMPEG_CONFIGURATION "\(.*\)"$/ffmpeg: \1/p' "$WORK/build/$arch/ffmpeg/config.h"
        sed -n 's/^#define FULLCONFIG "\(.*\)"$/mpv: \1/p' "$WORK/build/$arch/mpv/config.h"
        echo "needs: $(tr '\n' ' ' < "$WORK/build/$arch/imports")"
    done
} > "$OUT/BUILD.txt"
echo "licences.sh: LGPL, every library named: $ARCHES"
