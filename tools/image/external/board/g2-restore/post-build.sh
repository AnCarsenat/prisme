#!/bin/sh
# Buildroot post-build script of the NAND restore kit (phase 3; after board/common/post-build.sh):
# install pr1sme-nandrestore (tools/recovery/g2-restore, built by tools/image/build.sh g2-restore:
# PRISME_NANDRESTORE), then refuse a root filesystem holding any other tool that writes, erases,
# locks or marks MTD or UBI devices (the backup kit's list, its reader included: the data port has
# one program). tools/g2/check.sh checks the same names again in the kit's rootfs.cpio.uboot.
set -eu
TARGET_DIR=$1
if [ -z "${PRISME_NANDRESTORE:-}" ] || [ ! -x "$PRISME_NANDRESTORE" ]; then
    echo "post-build (g2-restore): PRISME_NANDRESTORE is not set or not executable; run tools/image/build.sh g2-restore" >&2
    exit 1
fi
install -D -m 0755 "$PRISME_NANDRESTORE" "$TARGET_DIR/usr/sbin/pr1sme-nandrestore"
bad=$(find "$TARGET_DIR" \( -name nandwrite -o -name nanddump -o -name nandtest -o -name nandflipbits \
    -o -name 'flash_*' -o -name flashcp -o -name mtd_debug -o -name mtdpart -o -name 'kobs-ng*' \
    -o -name 'ubi*' -o -name 'mkfs.ubifs' -o -name 'mkfs.jffs2' -o -name 'mtd-rotest' -o -name 'mtd-windowtest' \
    -o -name 'pr1sme-nanddump' -o -name '*.ko' \) -print)
if [ -n "$bad" ]; then
    echo "post-build (g2-restore): NAND writing tools in the root filesystem, refused:" >&2
    echo "$bad" >&2
    exit 1
fi
