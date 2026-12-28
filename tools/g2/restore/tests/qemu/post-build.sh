#!/bin/sh
# Post-build of the QEMU NAND restore test image (never a calculator kit): the restore tool and
# mtd-windowtest, a test program that TRIES erases, writes and marks inside and outside block 3
# and expects only the raw ones inside block 3 to succeed. tools/g2/check refuses a G2 kit that
# contains it.
set -eu
TARGET_DIR=$1
HERE=$(cd "$(dirname "$0")" && pwd)
[ -x "${PRISME_NANDRESTORE:-}" ] || { echo "post-build (nandrestore test): PRISME_NANDRESTORE missing" >&2; exit 1; }
install -D -m 0755 "$PRISME_NANDRESTORE" "$TARGET_DIR/usr/sbin/pr1sme-nandrestore"
"$HOST_DIR/bin/arm-buildroot-linux-musleabihf-gcc" -Os -static -Wall -Wextra -Werror \
    -o "$TARGET_DIR/usr/sbin/mtd-windowtest" "$HERE/mtd-windowtest.c"
