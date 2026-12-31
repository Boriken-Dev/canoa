#!/bin/sh
# Builds libmpv for Windows, x86-64 and Arm64, in a container on Linux.
#
#   sh build.sh WORK [image] [fetch] [windows]     every step when none is named
#
# WORK is a folder of this script's own: the downloads stay in WORK/dl, the result is WORK/out. Only `image` and
# `fetch` use the network. Environment: CONTAINER_ENGINE (podman), CONTAINER_ARGS (more arguments to `run`), JOBS,
# ARCHES ("x86_64 aarch64").
set -eu
HERE=$(cd "$(dirname "$0")" && pwd)

[ $# -ge 1 ] || { sed -n '2,8p' "$0" >&2; exit 2; }
mkdir -p "$1"
WORK=$(cd "$1" && pwd)
shift
steps=${*:-image fetch windows}
engine=${CONTAINER_ENGINE:-podman}
image=caney-libmpv-build

# The build empties folders inside WORK: it takes only one that is empty or was its own.
marker=$WORK/.caney-libmpv-work
if [ ! -f "$marker" ]; then
    [ -z "$(ls -A "$WORK")" ] || { echo "build.sh: $WORK is not empty and not a work folder of this script" >&2; exit 2; }
    : > "$marker"
fi

inside() { # arguments of `run`, the image, the command
    # shellcheck disable=SC2086
    "$engine" run --rm ${CONTAINER_ARGS:-} -v "$HERE:/recipe:ro" -v "$WORK:/work" \
        -e JOBS="${JOBS:-}" -e ARCHES="${ARCHES:-}" "$@"
}

for step in $steps; do
    case $step in
        image) "$engine" build -t "$image" -f "$HERE/Containerfile" "$HERE" ;;
        fetch) inside "$image" sh /recipe/fetch.sh ;;
        windows) inside --network=none "$image" sh /recipe/windows.sh ;;
        *) echo "build.sh: no step '$step'" >&2; exit 2 ;;
    esac
done
