#!/bin/sh
# Post-build of the QEMU storage test image (never a calculator kit): the G2 kit's real storage
# script (board/g2/rootfs-overlay/etc/init.d/S10pr1sme-storage, run by nandstorage-init, not by
# rcS) and mtd-storagetest, a test program that TRIES erases, writes and marks inside and outside
# blocks 512.. and expects only the ECC ones inside them to succeed, and replays a dump of the
# storage (the "reboot" of the test). tools/g2/check refuses a G2 kit that contains it.
set -eu
TARGET_DIR=$1
HERE=$(cd "$(dirname "$0")" && pwd)
install -D -m 0755 "$HERE/../../../../image/external/board/g2/rootfs-overlay/etc/init.d/S10pr1sme-storage" \
    "$TARGET_DIR/usr/sbin/S10pr1sme-storage"
"$HOST_DIR/bin/arm-buildroot-linux-musleabihf-gcc" -Os -static -Wall -Wextra -Werror \
    -o "$TARGET_DIR/usr/sbin/mtd-storagetest" "$HERE/mtd-storagetest.c"
