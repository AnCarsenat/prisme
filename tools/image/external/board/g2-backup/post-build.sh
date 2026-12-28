#!/bin/sh
# Buildroot post-build script of the NAND backup kit (after board/common/post-build.sh): install
# pr1sme-nanddump (tools/g2/backup, built by tools/image/build.sh g2-backup: PRISME_NANDDUMP),
# then refuse a root filesystem holding a tool that writes, erases, locks or marks MTD or UBI
# devices. tools/g2/check.sh checks the same names again in the kit's rootfs.cpio.uboot.
set -eu
TARGET_DIR=$1
if [ -z "${PRISME_NANDDUMP:-}" ] || [ ! -x "$PRISME_NANDDUMP" ]; then
    echo "post-build (g2-backup): PRISME_NANDDUMP is not set or not executable; run tools/image/build.sh g2-backup" >&2
    exit 1
fi
install -D -m 0755 "$PRISME_NANDDUMP" "$TARGET_DIR/usr/sbin/pr1sme-nanddump"
bad=$(find "$TARGET_DIR" \( -name nandwrite -o -name nanddump -o -name nandtest -o -name nandflipbits \
    -o -name 'flash_*' -o -name flashcp -o -name mtd_debug -o -name mtdpart -o -name 'kobs-ng*' \
    -o -name 'ubi*' -o -name 'mkfs.ubifs' -o -name 'mkfs.jffs2' -o -name 'mtd-rotest' -o -name '*.ko' \) -print)
if [ -n "$bad" ]; then
    echo "post-build (g2-backup): NAND writing tools in the root filesystem, refused:" >&2
    echo "$bad" >&2
    exit 1
fi
