#!/bin/sh
# Fetches every pin into /work/dl and checks it. The only step of the build that reads the sources' own servers.
set -eu
HERE=$(cd "$(dirname "$0")" && pwd)
. "$HERE/common.sh"
mkdir -p /work/dl
fetch_pins /work/dl
