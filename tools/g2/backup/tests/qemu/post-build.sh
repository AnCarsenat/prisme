#!/bin/sh
# Post-build of the QEMU NAND test image (never a calculator kit): the reader and mtd-rotest,
# a test program that TRIES every MTD write, erase, lock and bad-block mark and expects each to
# be refused. tools/g2/check refuses a G2 kit that contains it.
set -eu
TARGET_DIR=$1
HERE=$(cd "$(dirname "$0")" && pwd)
[ -x "${PRISME_NANDDUMP:-}" ] || { echo "post-build (nandtest): PRISME_NANDDUMP missing" >&2; exit 1; }
install -D -m 0755 "$PRISME_NANDDUMP" "$TARGET_DIR/usr/sbin/pr1sme-nanddump"
"$HOST_DIR/bin/arm-buildroot-linux-musleabihf-gcc" -Os -static -Wall -Wextra -Werror \
    -o "$TARGET_DIR/usr/sbin/mtd-rotest" "$HERE/mtd-rotest.c"
