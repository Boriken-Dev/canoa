# The pins: reading, fetching, checking and unpacking them. Sourced, with HERE set to this folder.

# name version use licence sha256 address archives licence-files
# With HOST set, a build on a computer of that processor: the sources of `pins`, the tools of `pins.windows`.
pins() {
    if [ -z "${HOST:-}" ]; then
        grep -Ev '^[[:space:]]*(#|$)' "$HERE/pins"
    else
        grep -Ev '^[[:space:]]*(#|$)' "$HERE/pins" | awk '$3 != "tool"'
        grep -Ev '^[[:space:]]*(#|$)' "$HERE/pins.windows" | awk -v host="-$HOST" '
            $1 ~ /-(x86_64|aarch64)$/ { at = length($1) - length(host) + 1
                if (at < 1 || substr($1, at) != host) next
                sub(/-(x86_64|aarch64)$/, "", $1) }
            { print }'
    fi
}

# The name a pin is kept under: addresses end in names like v1.0.tar.gz.
file_of() { # name version address
    case $3 in
        *.tar.gz) echo "$1-$2.tar.gz" ;;
        *.tar.xz) echo "$1-$2.tar.xz" ;;
        *.zip | *.nupkg) echo "${3##*/}" ;;
        *) echo "$1" ;;
    esac
}

pin_file() { # name
    pins | awk -v n="$1" '$1 == n { print $2, $6 }' | { read -r version address && file_of "$1" "$version" "$address"; }
}

# Fetches into the folder what is not there, and checks every file, fetched now or before.
fetch_pins() { # folder
    pins | while read -r name version _ _ sha256 address _ _; do
        file=$1/$(file_of "$name" "$version" "$address")
        if [ ! -f "$file" ]; then
            echo "fetching $name $version"
            "${CURL:-curl}" -fsSL --retry 5 --retry-all-errors -o "$file.part.$$" "$address"
            mv -f "$file.part.$$" "$file" || [ -f "$file" ] # another build's may be there first
        fi
        echo "$sha256  $file" | sha256sum -c - > /dev/null || { rm -f "$file"; echo "$address did not give what the pins name" >&2; exit 1; }
    done
}

# Every file of the folder against its pin, with no network.
check_pins() { # folder
    pins | while read -r name version _ _ sha256 address _ _; do
        file=$1/$(file_of "$name" "$version" "$address")
        echo "$sha256  $file" | sha256sum -c - > /dev/null || { echo "$file is missing or changed: run the fetch step" >&2; exit 1; }
    done
}

# Unpacks a pin's archive without its top folder, and applies the patches named for it.
unpack() { # name downloads folder
    mkdir -p "$3"
    # Test data no build here reads, with names too long for Windows' 260 characters of path.
    case $1 in
        harfbuzz) skip=test ;;
        meson) skip='test cases' ;;
        *) skip=.nothing ;;
    esac
    printf '*/%s\n*/%s/*\n' "$skip" "$skip" > "$3.skip"
    tar -xf "$2/$(pin_file "$1")" -C "$3" --strip-components=1 --no-same-owner -X "$3.skip"
    for patch in "$HERE/patches/$1"-*.patch; do
        [ -f "$patch" ] || continue
        (cd "$3" && patch -p1 -i "$patch")
    done
}
