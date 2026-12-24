#!/bin/sh
# Buildroot post-build script: install the pr1sme binary built by tools/image/build.sh
# (PRISME_BIN: the real launcher once it exists, else the stand-in, both named pr1sme).
set -eu
TARGET_DIR=$1
if [ -z "${PRISME_BIN:-}" ] || [ ! -x "$PRISME_BIN" ]; then
    echo "post-build: PRISME_BIN is not set or not executable; run tools/image/build.sh" >&2
    exit 1
fi
install -D -m 0755 "$PRISME_BIN" "$TARGET_DIR/usr/bin/pr1sme"
# Files under /home/user belong to the user the launcher will run as (root for now).
chmod 0755 "$TARGET_DIR/usr/sbin/pr1sme-session"
