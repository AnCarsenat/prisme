#!/bin/sh
# Post-build of the QEMU Pr1sme install test image (never a calculator kit): the restore tool and
# mtd-osinstalltest, a test program that TRIES erases, writes and marks inside and outside blocks
# 4.. and expects only the raw ones inside them to succeed. tools/g2/check refuses a G2 kit that
# contains it.
set -eu
TARGET_DIR=$1
HERE=$(cd "$(dirname "$0")" && pwd)
[ -x "${PRISME_OSINSTALL:-}" ] || { echo "post-build (osinstall test): PRISME_OSINSTALL missing" >&2; exit 1; }
install -D -m 0755 "$PRISME_OSINSTALL" "$TARGET_DIR/usr/sbin/pr1sme-osinstall"
"$HOST_DIR/bin/arm-buildroot-linux-musleabihf-gcc" -Os -static -Wall -Wextra -Werror \
    -o "$TARGET_DIR/usr/sbin/mtd-osinstalltest" "$HERE/mtd-osinstalltest.c"
