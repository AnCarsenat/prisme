#!/bin/sh
# Post-build of the QEMU NAND install test image (never a calculator kit): the install tool and
# mtd-installtest, a test program that TRIES erases, writes and marks inside and outside blocks
# 0..3 and expects only the raw ones inside blocks 0..3 to succeed. tools/g2/check refuses a G2 kit
# that contains it.
set -eu
TARGET_DIR=$1
HERE=$(cd "$(dirname "$0")" && pwd)
[ -x "${PRISME_NANDINSTALL:-}" ] || { echo "post-build (nandinstall test): PRISME_NANDINSTALL missing" >&2; exit 1; }
install -D -m 0755 "$PRISME_NANDINSTALL" "$TARGET_DIR/usr/sbin/pr1sme-nandinstall"
"$HOST_DIR/bin/arm-buildroot-linux-musleabihf-gcc" -Os -static -Wall -Wextra -Werror \
    -o "$TARGET_DIR/usr/sbin/mtd-installtest" "$HERE/mtd-installtest.c"
