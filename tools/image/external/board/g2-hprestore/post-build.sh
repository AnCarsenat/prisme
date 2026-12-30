#!/bin/sh
# Buildroot post-build script of the HP restore kit (after board/common/post-build.sh): install
# pr1sme-hprestore (tools/recovery/g2-hprestore, built by tools/image/build.sh g2-hprestore:
# PRISME_HPRESTORE), then refuse a root filesystem holding any other tool that writes, erases,
# locks or marks MTD or UBI devices (the other kits' tools included: the data port has one
# program). tools/g2/check.sh checks the same names again in the kit's rootfs.cpio.uboot.
set -eu
TARGET_DIR=$1
if [ -z "${PRISME_HPRESTORE:-}" ] || [ ! -x "$PRISME_HPRESTORE" ]; then
    echo "post-build (g2-hprestore): PRISME_HPRESTORE is not set or not executable; run tools/image/build.sh g2-hprestore" >&2
    exit 1
fi
install -D -m 0755 "$PRISME_HPRESTORE" "$TARGET_DIR/usr/sbin/pr1sme-hprestore"
bad=$(find "$TARGET_DIR" \( -name nandwrite -o -name nanddump -o -name nandtest -o -name nandflipbits \
    -o -name 'flash_*' -o -name flashcp -o -name mtd_debug -o -name mtdpart -o -name 'kobs-ng*' \
    -o -name 'ubi*' -o -name 'mkfs.ubifs' -o -name 'mkfs.jffs2' -o -name 'mtd-rotest' -o -name 'mtd-windowtest' \
    -o -name 'mtd-installtest' -o -name 'mtd-hprestoretest' -o -name 'mtd-osinstalltest' -o -name 'pr1sme-osinstall' -o -name 'pr1sme-nanddump' -o -name 'pr1sme-nandrestore' \
    -o -name 'pr1sme-nandinstall' -o -name '*.ko' \) -print)
if [ -n "$bad" ]; then
    echo "post-build (g2-hprestore): NAND writing tools in the root filesystem, refused:" >&2
    echo "$bad" >&2
    exit 1
fi
