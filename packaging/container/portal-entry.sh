#!/bin/sh
# The portal's first process in the image of Containerfile: makes the name service files the image's /etc links to, then becomes
# `canoa portal`. They are the image's own (the portal's account, the proxy's group) with the lines the operator mounts at
# /etc/canoa/directory/passwd and /etc/canoa/directory/group after them: the accounts a person may sign in as, which the portal
# looks up like any other. An instance does not run this: `canoa container-entry` makes the person's.
set -eu

etc=/run/canoa/etc
directory=/etc/canoa/directory

mkdir -p "$etc"
for file in passwd group; do
    cat "/usr/share/canoa/etc/$file" > "$etc/$file"
    if [ -f "$directory/$file" ]; then
        cat "$directory/$file" >> "$etc/$file"
    fi
done

exec canoa portal --config "${CANOA_CONFIG:-/etc/canoa/canoa.cfg}" "$@"
