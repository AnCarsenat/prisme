#!/usr/bin/env bash
# Build the Pr1sme Linux image: kernel (zImage), device tree, and an initramfs root
# filesystem with BusyBox, MicroPython and /usr/bin/pr1sme. Everything happens in
# ~/.cache/prisme (PRISME_CACHE): no sudo, nothing installed on the system.
#
#   tools/image/build.sh            # = qemu: QEMU mcimx6ul-evk (i.MX6UL), see run-qemu.sh
#   tools/image/build.sh g2         # HP Prime G2: the G2 kit (the RAM boot, tools/g2/ramboot, and what
#                                   # install-pr1sme.sh puts in the NAND, with the NAND boot's tree and
#                                   # its storage), checked by tools/g2/check.sh, deleted if a check fails
#   tools/image/build.sh g2-backup  # HP Prime G2: the read-only NAND backup kit (tools/g2/backup,
#                                   # phase 1), its own output (out-g2-backup/kit), checked the same
#   tools/image/build.sh qemu-nandtest  # TEST image: the backup kit's read-only NAND layers on
#                                   # QEMU with a simulated NAND (tools/g2/backup/tests)
#   tools/image/build.sh g2-restore # HP Prime G2: the NAND restore kit (phase 3: block 3 alone,
#                                   # tools/recovery/g2-restore), its own output (out-g2-restore/kit)
#   tools/image/build.sh qemu-nandrestore  # TEST image: the restore kit's write window on QEMU with
#                                   # a simulated NAND (tools/g2/restore/tests)
#   tools/image/build.sh g2-install # HP Prime G2: the NAND install kit (phase 4a: blocks 0..3,
#                                   # tools/recovery/g2-install), its own output (out-g2-install/kit)
#   tools/image/build.sh qemu-nandinstall  # TEST image: the install kit's write window on QEMU with
#                                   # a simulated NAND (tools/g2/install/tests)
#   tools/image/build.sh g2-hprestore  # HP Prime G2: the HP restore kit (HP OS back from the backup,
#                                   # blocks 4..4095, tools/recovery/g2-hprestore), out-g2-hprestore/kit
#   tools/image/build.sh qemu-nandhprestore  # TEST image: the HP restore kit's write window on QEMU
#                                   # with a simulated NAND (tools/g2/restore/tests)
#   tools/image/build.sh g2-osinstall  # HP Prime G2: the Pr1sme install kit (Pr1sme alone in the NAND,
#                                   # blocks 12..4095, tools/recovery/g2-osinstall), out-g2-osinstall/kit
#   tools/image/build.sh qemu-nandosinstall  # TEST image: its write window on QEMU (tools/g2/osinstall/tests)
#   tools/image/build.sh qemu-nandstorage  # TEST image: the G2 kit's storage window, UBI and UBIFS on QEMU
#                                   # (tools/g2/storage/tests)
#   tools/image/build.sh qemu source  # only download every source and check its hash
#
# Environment:
#   PRISME_BIN=path     use this ARM binary as /usr/bin/pr1sme instead of building prisme-device
#   PRISME_NO_GIAC=1    build pr1sme without Giac
#   PRISME_APPS=doom    qemu, g2: also put these custom apps' bundles in the image, in
#                       /usr/share/pr1sme/apps/NAME.p1app, NOT installed (the owner installs one
#                       with `pr1sme --install-app`, payloads/linux-calc/apps/external). Without it
#                       the image has none; the bundles are always in images/apps/ (doom.p1app:
#                       about 29 MiB, 10 MiB more in the compressed rootfs when included).
#   PRISME_G2_DISPLAY=file  g2: display values to build into the kit (default
#                       $PRISME_CACHE/g2-display.txt if it exists; lines KEY=VALUE as printed by
#                       pr1sme-display --save on the calculator; applied at boot)
#
# Downloads, each checked before use: Buildroot (pinned SHA-256, from buildroot.org), GNU bc if
# the system has none (pinned SHA-256, from ftp.gnu.org; the kernel build needs it), and what
# Buildroot itself fetches (kernel.org, BusyBox), checked against the hashes that ship with that
# Buildroot release. The toolchain and Giac come from tools/giac/build-arm.sh, MicroPython from
# tools/micropython/build.sh (pinned release commit).
set -euo pipefail
ROOT=$(cd "$(dirname "$0")/../.." && pwd)
HERE=$ROOT/tools/image
TARGET=${1:-qemu}
ACTION=${2:-all}

CACHE=${PRISME_CACHE:-$HOME/.cache/prisme}
BR_VERSION=2026.11
BR_SHA=55ca95e9c864403ebd87e346110a68d8c079644e9922cd886872674e4797d616
BR_URL=https://buildroot.org/downloads/buildroot-$BR_VERSION.tar.xz
BC_VERSION=1.08.2
BC_SHA=ae470fec429775653e042015edc928d07c8c3b2fc59765172a330d3d87785f86
BC_URL=https://ftp.gnu.org/gnu/bc/bc-$BC_VERSION.tar.gz
TC=$CACHE/armtc/armv7-eabihf--musl--stable-2026.08-1
RUST_TARGET=armv7-unknown-linux-musleabihf

IMG=$CACHE/image
DL=$IMG/dl
BR=$IMG/buildroot-$BR_VERSION
HOSTTOOLS=$CACHE/hosttools
JOBS=${PRISME_JOBS:-4}

case $TARGET in
    qemu) DEFCONFIG=pr1sme_qemu_defconfig ;;
    g2) DEFCONFIG=pr1sme_g2_defconfig ;;
    g2-backup) DEFCONFIG=pr1sme_g2_backup_defconfig ;;
    qemu-nandtest) DEFCONFIG=pr1sme_qemu_nandtest_defconfig ;;
    g2-restore) DEFCONFIG=pr1sme_g2_restore_defconfig ;;
    qemu-nandrestore) DEFCONFIG=pr1sme_qemu_nandrestore_defconfig ;;
    g2-install) DEFCONFIG=pr1sme_g2_install_defconfig ;;
    qemu-nandinstall) DEFCONFIG=pr1sme_qemu_nandinstall_defconfig ;;
    g2-hprestore) DEFCONFIG=pr1sme_g2_hprestore_defconfig ;;
    qemu-nandhprestore) DEFCONFIG=pr1sme_qemu_nandhprestore_defconfig ;;
    g2-osinstall) DEFCONFIG=pr1sme_g2_osinstall_defconfig ;;
    qemu-nandosinstall) DEFCONFIG=pr1sme_qemu_nandosinstall_defconfig ;;
    qemu-nandstorage) DEFCONFIG=pr1sme_qemu_nandstorage_defconfig ;;
    *) echo "usage: $0 [qemu|g2|g2-backup|qemu-nandtest|g2-restore|qemu-nandrestore|g2-install|qemu-nandinstall|g2-hprestore|qemu-nandhprestore|g2-osinstall|qemu-nandosinstall|qemu-nandstorage]" >&2; exit 2 ;;
esac
OUT=$IMG/out-$TARGET
# The G2 kits (U-Boot, the display values, the kit and its check): the RAM-boot kit, the NAND
# backup kit and the NAND restore kit. The NAND reader (pr1sme-nanddump): the backup kit and its
# QEMU test. The block-3 restore tool (pr1sme-nandrestore): the restore kit and its QEMU test.
# The install tool (pr1sme-nandinstall, blocks 0..3): the install kit and its QEMU test.
# The QEMU test images have no pr1sme and no MicroPython.
# The HP restore tool (pr1sme-hprestore, blocks 4..4095): the HP restore kit and its QEMU test.
# The Pr1sme install tool (pr1sme-osinstall, blocks 12..4095): the Pr1sme install kit and its test.
G2=0; NANDDUMP=0; NANDRESTORE=0; NANDINSTALL=0; HPRESTORE=0; OSINSTALL=0; TESTIMG=0
case $TARGET in g2|g2-backup|g2-restore|g2-install|g2-hprestore|g2-osinstall) G2=1 ;; esac
case $TARGET in g2-backup|qemu-nandtest) NANDDUMP=1 ;; esac
case $TARGET in g2-restore|qemu-nandrestore) NANDRESTORE=1 ;; esac
case $TARGET in g2-install|qemu-nandinstall) NANDINSTALL=1 ;; esac
case $TARGET in g2-hprestore|qemu-nandhprestore) HPRESTORE=1 ;; esac
case $TARGET in g2-osinstall|qemu-nandosinstall) OSINSTALL=1 ;; esac
case $TARGET in qemu-nandtest|qemu-nandrestore|qemu-nandinstall|qemu-nandhprestore|qemu-nandosinstall|qemu-nandstorage) TESTIMG=1 ;; esac
# The G2 kit's storage (the window at blocks 512..4095, UBI, UBIFS): the G2 kit and its QEMU test.
STORAGE=0
case $TARGET in g2|qemu-nandstorage) STORAGE=1 ;; esac

# fetch URL FILE SHA256: download unless present and matching; refuse a mismatch.
fetch() {
    local url=$1 file=$2 sha=$3
    if ! echo "$sha  $file" | sha256sum -c --quiet 2>/dev/null; then
        curl -fsSL --proto '=https' -o "$file" "$url"
    fi
    if ! echo "$sha  $file" | sha256sum -c --quiet; then
        echo "$file does not match its pinned SHA-256: refusing to use it." >&2
        exit 1
    fi
}

mkdir -p "$DL" "$HOSTTOOLS/bin"
start=$(date +%s)

# 1. Toolchain and Giac (both from tools/giac/build-arm.sh).
if [ ! -x "$TC/bin/arm-buildroot-linux-musleabihf-gcc" ] ||
   { [ -z "${PRISME_NO_GIAC:-}" ] && [ ! -f "$CACHE/giac-arm/install/lib/libgiac.a" ]; }; then
    echo "== toolchain and Giac for ARM (tools/giac/build-arm.sh)"
    "$ROOT/tools/giac/build-arm.sh"
fi

# 2. Host tools Buildroot requires and that the system may lack (bc).
if ! command -v bc >/dev/null && [ ! -x "$HOSTTOOLS/bin/bc" ]; then
    echo "== GNU bc $BC_VERSION (host tool for the kernel build)"
    mkdir -p "$HOSTTOOLS/src"
    (cd "$HOSTTOOLS/src" && fetch "$BC_URL" "bc-$BC_VERSION.tar.gz" "$BC_SHA" &&
        rm -rf "bc-$BC_VERSION" && tar xzf "bc-$BC_VERSION.tar.gz" && cd "bc-$BC_VERSION" &&
        ./configure --prefix="$HOSTTOOLS" > ../bc.log 2>&1 &&
        make -j"$JOBS" MAKEINFO=true >> ../bc.log 2>&1 && make install MAKEINFO=true >> ../bc.log 2>&1)
fi

# 3. MicroPython: the pinned, tested static ARM build (tools/micropython/build.sh, ADR-0015).
#    (Not in the NAND test images.)
MPY=$CACHE/micropython/ports/unix/build-arm/micropython
if [ "$TESTIMG" = 0 ]; then
    echo "== MicroPython for ARM (tools/micropython/build.sh --arm)"
    "$ROOT/tools/micropython/build.sh" --arm
fi

# Buildroot.
(cd "$DL" && fetch "$BR_URL" "buildroot-$BR_VERSION.tar.xz" "$BR_SHA")
[ -d "$BR" ] || tar xJf "$DL/buildroot-$BR_VERSION.tar.xz" -C "$IMG"

# G2: the display values to build in (pr1sme-display --save), checked here: only the known
# settings, whole numbers (gamma: 8 of them). pr1sme-display checks the ranges again at boot.
DISPLAY_CONF=
if [ "$G2" = 1 ]; then
    DISPLAY_CONF=${PRISME_G2_DISPLAY:-$CACHE/g2-display.txt}
    if [ -f "$DISPLAY_CONF" ]; then
        DISPLAY_CONF=$(realpath "$DISPLAY_CONF")
        bad=$(grep -vE '^[[:space:]]*(#.*)?$|^(hshift|vshift|swizzle|clk|vcom_amp|vcom_high|vreg1out|contrast|brightness)=-?[0-9]{1,3}$|^gamma=[0-9]{1,3}(,[0-9]{1,3}){7}$' "$DISPLAY_CONF" || true)
        [ -z "$bad" ] || { echo "$DISPLAY_CONF: not a display setting: $bad" >&2; exit 1; }
        echo "== display values from $DISPLAY_CONF:" $(grep -v '^[[:space:]]*#' "$DISPLAY_CONF")
    elif [ -n "${PRISME_G2_DISPLAY:-}" ]; then
        echo "PRISME_G2_DISPLAY=$PRISME_G2_DISPLAY: no such file" >&2
        exit 1
    else
        DISPLAY_CONF=
    fi
fi

# Custom apps' bundles to put in the image (not installed): only the known ones.
APPS=${PRISME_APPS:-}
for a in $APPS; do
    case $a in
        doom) ;;
        *) echo "PRISME_APPS: unknown app '$a' (known: doom)" >&2; exit 2 ;;
    esac
done
case $TARGET in qemu|g2) ;; *) [ -z "$APPS" ] || { echo "PRISME_APPS: only for the qemu and g2 images" >&2; exit 2; } ;; esac
# The Freedoom bundle's zip is unpacked by Buildroot with the system's unzip.
command -v unzip >/dev/null || { echo "build.sh needs unzip (Freedoom's release is a zip)" >&2; exit 1; }

# Buildroot, with a clean environment (it refuses some variables, and its PATH must be sane).
BIN=
NDUMP=
NRESTORE=
NINSTALL=
NHPRESTORE=
NOSINSTALL=
br() {
    env -i HOME="$HOME" TERM="${TERM:-dumb}" LANG=C.UTF-8 \
        PATH="$HOSTTOOLS/bin:/usr/local/bin:/usr/bin:/bin" \
        PRISME_TC="$TC" PRISME_BIN="$BIN" PRISME_MICROPYTHON="$MPY" PRISME_G2_DISPLAY="$DISPLAY_CONF" PRISME_APPS="$APPS" BR2_DL_DIR="$DL" \
        PRISME_NANDDUMP="$NDUMP" PRISME_NANDRESTORE="$NRESTORE" PRISME_NANDINSTALL="$NINSTALL" PRISME_HPRESTORE="$NHPRESTORE" PRISME_OSINSTALL="$NOSINSTALL" \
        make -C "$BR" O="$OUT" BR2_EXTERNAL="$HERE/external" BR2_JLEVEL="$JOBS" "$@"
}
if [ "$ACTION" = source ]; then
    br "$DEFCONFIG" > /dev/null
    br source
    echo "All sources are in $DL, checked against this Buildroot release's hashes."
    exit 0
fi

# 4. The pr1sme binary: PRISME_BIN if given, else prisme-device (payloads/linux-calc/device)
#    built here, with Giac linked in unless PRISME_NO_GIAC is set. Stripped for the image.
mkdir -p "$OUT/pr1sme-bin"
export CARGO_BUILD_JOBS=${CARGO_BUILD_JOBS:-3}
if [ "$TESTIMG" = 1 ]; then
    : # the NAND test images have no pr1sme
elif [ -n "${PRISME_BIN:-}" ]; then
    SRC_BIN=$(realpath "$PRISME_BIN")
    echo "== pr1sme: using $SRC_BIN"
else
    export CARGO_BUILD_JOBS=${CARGO_BUILD_JOBS:-3}
    if [ -z "${PRISME_NO_GIAC:-}" ]; then
        echo "== pr1sme: prisme-device, with Giac"
        TD=$ROOT/target/image-giac
        (cd "$ROOT" && "$ROOT/tools/giac/arm-env.sh" cargo build --release --locked --target $RUST_TARGET \
            --target-dir "$TD" --features giac -p prisme-device --bin pr1sme)
    else
        echo "== pr1sme: prisme-device, without Giac"
        TD=$ROOT/target
        (cd "$ROOT" && cargo build --release --locked --target $RUST_TARGET -p prisme-device --bin pr1sme)
    fi
    SRC_BIN=$TD/$RUST_TARGET/release/pr1sme
fi
if [ "$TESTIMG" = 0 ]; then
    file "$SRC_BIN" | grep -q 'ARM' || { echo "$SRC_BIN is not an ARM binary" >&2; exit 1; }
    BIN=$OUT/pr1sme-bin/pr1sme
    "$TC/bin/arm-buildroot-linux-musleabihf-strip" -o "$BIN" "$SRC_BIN"
fi
# The NAND reader (tools/g2/backup: opens the NAND read-only, refuses a writeable device).
if [ "$NANDDUMP" = 1 ]; then
    echo "== pr1sme-nanddump (tools/g2/backup)"
    (cd "$ROOT" && cargo build --release --locked --target $RUST_TARGET -p prisme-g2-backup --bin pr1sme-nanddump)
    NDUMP=$OUT/pr1sme-bin/pr1sme-nanddump
    "$TC/bin/arm-buildroot-linux-musleabihf-strip" -o "$NDUMP" "$ROOT/target/$RUST_TARGET/release/pr1sme-nanddump"
fi
# The block-3 restore tool (tools/recovery/g2-restore: reads blocks 0..3 through the read-only
# whole-chip partition, writes only the block-3 partition, refuses any other layout).
if [ "$NANDRESTORE" = 1 ]; then
    echo "== pr1sme-nandrestore (tools/recovery/g2-restore)"
    (cd "$ROOT" && cargo build --release --locked --target $RUST_TARGET -p prisme-g2-restore --bin pr1sme-nandrestore)
    NRESTORE=$OUT/pr1sme-bin/pr1sme-nandrestore
    "$TC/bin/arm-buildroot-linux-musleabihf-strip" -o "$NRESTORE" "$ROOT/target/$RUST_TARGET/release/pr1sme-nandrestore"
fi
# The install tool (tools/recovery/g2-install: reads blocks 0..3 through the read-only whole-chip
# partition, writes only the blocks 0..3 partition, in a declared descending plan).
if [ "$NANDINSTALL" = 1 ]; then
    echo "== pr1sme-nandinstall (tools/recovery/g2-install)"
    (cd "$ROOT" && cargo build --release --locked --target $RUST_TARGET -p prisme-g2-nandinstall --bin pr1sme-nandinstall)
    NINSTALL=$OUT/pr1sme-bin/pr1sme-nandinstall
    "$TC/bin/arm-buildroot-linux-musleabihf-strip" -o "$NINSTALL" "$ROOT/target/$RUST_TARGET/release/pr1sme-nandinstall"
fi
# The HP restore tool (tools/recovery/g2-hprestore: reads blocks 4..4095 through the read-only
# whole-chip partition, writes only the blocks 4..4095 partition, in a declared ascending plan).
if [ "$HPRESTORE" = 1 ]; then
    echo "== pr1sme-hprestore (tools/recovery/g2-hprestore)"
    (cd "$ROOT" && cargo build --release --locked --target $RUST_TARGET -p prisme-g2-hprestore --bin pr1sme-hprestore)
    NHPRESTORE=$OUT/pr1sme-bin/pr1sme-hprestore
    "$TC/bin/arm-buildroot-linux-musleabihf-strip" -o "$NHPRESTORE" "$ROOT/target/$RUST_TARGET/release/pr1sme-hprestore"
fi
# The Pr1sme install tool (tools/recovery/g2-osinstall: reads blocks 12..4095 through the read-only
# whole-chip partition, writes only the blocks 12..4095 partition, in a declared ascending plan).
if [ "$OSINSTALL" = 1 ]; then
    echo "== pr1sme-osinstall (tools/recovery/g2-osinstall)"
    (cd "$ROOT" && cargo build --release --locked --target $RUST_TARGET -p prisme-g2-osinstall --bin pr1sme-osinstall)
    NOSINSTALL=$OUT/pr1sme-bin/pr1sme-osinstall
    "$TC/bin/arm-buildroot-linux-musleabihf-strip" -o "$NOSINSTALL" "$ROOT/target/$RUST_TARGET/release/pr1sme-osinstall"
fi
WINDOW=$ROOT/platform/nand/g2-write-window/linux

# 5. Buildroot. Buildroot does not notice a changed kernel fragment or patch by itself: rebuild
#    the kernel when they differ from the ones last built (both images take the G2's patches).
echo "== Buildroot $BR_VERSION: $DEFCONFIG"
br "$DEFCONFIG" > /dev/null
FRAGMENT=$OUT/linux.fragment.current
cat "$HERE/external/board/common/linux.fragment" "$HERE"/external/board/common/linux/patches/*.patch \
    "$HERE"/external/board/g2/linux/patches/*.patch > "$FRAGMENT"
if [ "$G2" = 1 ]; then
    cat "$HERE/external/board/g2/linux/linux.fragment" \
        "$HERE/external/board/g2/linux/imx6ull-hp-prime-g2.dts" >> "$FRAGMENT"
fi
if [ "$NANDDUMP" = 1 ]; then
    cat "$HERE/external/board/g2-backup/linux/linux.fragment" \
        "$HERE/external/board/g2-backup/linux/imx6ull-hp-prime-g2-backup.dts" \
        "$HERE"/external/board/g2-backup/linux/patches/*.patch >> "$FRAGMENT"
fi
if [ "$NANDRESTORE" = 1 ]; then
    cat "$HERE/external/board/g2-restore/linux/linux.fragment" >> "$FRAGMENT"
    cat "$WINDOW/imx6ull-hp-prime-g2-restore.dts" "$WINDOW"/patches/*.patch >> "$FRAGMENT"
fi
if [ "$NANDINSTALL" = 1 ]; then
    cat "$HERE/external/board/g2-install/linux/linux.fragment" >> "$FRAGMENT"
    cat "$WINDOW/imx6ull-hp-prime-g2-install.dts" "$WINDOW"/patches/*.patch "$WINDOW"/install/*.patch >> "$FRAGMENT"
fi
if [ "$HPRESTORE" = 1 ]; then
    cat "$HERE/external/board/g2-hprestore/linux/linux.fragment" >> "$FRAGMENT"
    cat "$WINDOW/imx6ull-hp-prime-g2-hprestore.dts" "$WINDOW"/patches/*.patch "$WINDOW"/hprestore/*.patch >> "$FRAGMENT"
fi
if [ "$STORAGE" = 1 ]; then
    cat "$HERE/external/board/g2/linux/storage.fragment" >> "$FRAGMENT"
    cat "$WINDOW/imx6ull-hp-prime-g2-nand.dts" "$WINDOW"/patches/*.patch "$WINDOW"/storage/*.patch >> "$FRAGMENT"
fi
if [ "$OSINSTALL" = 1 ]; then
    cat "$HERE/external/board/g2-osinstall/linux/linux.fragment" >> "$FRAGMENT"
    cat "$WINDOW/imx6ull-hp-prime-g2-osinstall.dts" "$WINDOW"/patches/*.patch "$WINDOW"/osinstall/*.patch >> "$FRAGMENT"
fi
[ "$TARGET" != qemu-nandtest ] || cat "$ROOT/tools/g2/backup/tests/qemu/nandtest.fragment" >> "$FRAGMENT"
[ "$TARGET" != qemu-nandrestore ] || cat "$ROOT/tools/g2/restore/tests/qemu/nandrestore.fragment" >> "$FRAGMENT"
[ "$TARGET" != qemu-nandinstall ] || cat "$ROOT/tools/g2/install/tests/qemu/nandinstall.fragment" >> "$FRAGMENT"
[ "$TARGET" != qemu-nandhprestore ] || cat "$ROOT/tools/g2/restore/tests/qemu-hp/nandhprestore.fragment" >> "$FRAGMENT"
[ "$TARGET" != qemu-nandosinstall ] || cat "$ROOT/tools/g2/osinstall/tests/qemu/nandosinstall.fragment" >> "$FRAGMENT"
[ "$TARGET" != qemu-nandstorage ] || cat "$ROOT/tools/g2/storage/tests/qemu/nandstorage.fragment" >> "$FRAGMENT"
if [ -d "$OUT/build" ] && ! cmp -s "$FRAGMENT" "$OUT/linux.fragment.built"; then
    echo "== kernel fragment changed: rebuilding the kernel"
    br linux-dirclean
fi
# Nor a changed BusyBox fragment (the G2 kit's: its two UBI applets).
if [ "$STORAGE" = 1 ] && [ -d "$OUT/build" ] &&
   ! cmp -s "$HERE/external/board/g2/busybox.fragment" "$OUT/busybox.fragment.built"; then
    echo "== BusyBox fragment changed: rebuilding BusyBox"
    br busybox-dirclean
fi
if [ "$G2" = 1 ] && [ -d "$OUT/build" ] &&
   ! cat "$HERE"/external/board/g2/uboot/*.patch | cmp -s - "$OUT/uboot.patches.built"; then
    echo "== U-Boot patches changed: rebuilding U-Boot"
    br uboot-dirclean
fi
br
cp "$FRAGMENT" "$OUT/linux.fragment.built"
[ "$STORAGE" != 1 ] || cp "$HERE/external/board/g2/busybox.fragment" "$OUT/busybox.fragment.built"
[ "$G2" != 1 ] || cat "$HERE"/external/board/g2/uboot/*.patch > "$OUT/uboot.patches.built"

# 6. G2: assemble the RAM-boot kit and check it; a kit that fails a check is deleted.
I=$OUT/images
if [ "$G2" = 1 ]; then
    KIT=$OUT/kit
    rm -rf "$KIT"
    mkdir -p "$KIT"
    UB=$(ls -d "$OUT"/build/uboot-*/ | head -1)
    LK=$(ls -d "$OUT"/build/linux-[0-9]*/ | head -1)
    cp "$I/u-boot-dtb.imx" "$I/zImage" "$I/rootfs.cpio.uboot" "$KIT/"
    cp "$UB/u-boot.dtb" "$KIT/u-boot.dtb"
    cp "$UB/.config" "$KIT/u-boot.config"
    cp "$LK/.config" "$KIT/linux.config"
    if [ "$TARGET" = g2 ]; then
        KIND="G2 kit (RAM boot; NAND boot with Pr1sme's storage in blocks 512..4095)"
        cp "$I/imx6ull-hp-prime-g2.dtb" "$I/imx6ull-hp-prime-g2-nand.dtb" "$KIT/"
        cp "$ROOT/tools/g2/ramboot/ramboot.uu" "$KIT/"
        cp "$(ls -d "$OUT"/build/busybox-*/ | head -1)/.config" "$KIT/busybox.config"
        cp "$WINDOW"/patches/0001-*.patch "$KIT/nand-write-window.patch"
        cp "$WINDOW"/storage/0001-*.patch "$KIT/nand-storage-window.patch"
        # Both patches are in the kernel that was built: every window line of the first in the built
        # source tree (the storage patch replaces lines one for one), and the storage's own lines.
        for f in drivers/mtd/mtdcore.c drivers/mtd/nand/raw/nand_base.c drivers/mtd/nand/raw/nand_bbt.c \
                 drivers/mtd/nand/raw/internals.h drivers/mtd/nand/raw/gpmi-nand/gpmi-nand.c \
                 include/linux/mtd/mtd.h include/linux/mtd/rawnand.h; do
            want=$(awk -v f="b/$f" '$0 == "+++ " f {on=1; next} /^\+\+\+ / {on=0} on && /^\+.*CONFIG_PR1SME_NAND_WRITE_WINDOW/ {n++} END {print n+0}' "$KIT/nand-write-window.patch")
            have=$(grep -c 'CONFIG_PR1SME_NAND_WRITE_WINDOW' "$LK/$f" || true)
            if [ "$want" = 0 ] || [ "$have" != "$want" ]; then
                rm -rf "$KIT"
                echo "build.sh g2: $f in the built kernel has $have window lines, the patch $want" >&2
                exit 1
            fi
        done
        for want in "drivers/mtd/mtdcore.c:Pr1sme storage: ECC, data only, the window" \
                    "drivers/mtd/mtdcore.c:Pr1sme storage: a block of the window only" \
                    "drivers/mtd/nand/raw/nand_base.c:Pr1sme storage: ECC, data only, the window" \
                    "drivers/mtd/nand/raw/nand_base.c:PR1SME_NAND_WINDOW_FIRST >= 4) &&" \
                    "drivers/mtd/nand/raw/gpmi-nand/gpmi-nand.c:Pr1sme storage: a page of the window only" \
                    "include/linux/mtd/mtd.h:static_assert(CONFIG_PR1SME_NAND_WINDOW_FIRST == 512 &&"; do
            if ! grep -qF "${want#*:}" "$LK/${want%%:*}"; then
                rm -rf "$KIT"
                echo "build.sh g2: ${want%%:*} in the built kernel lacks the storage patch's \"${want#*:}\"" >&2
                exit 1
            fi
        done
        if [ "$(awk '/^config PR1SME_NAND_WINDOW_(FIRST|LAST)$/{on=1} on && /range/{print; on=0}' "$LK/drivers/mtd/Kconfig" | tr -d '\t' | tr '\n' ' ')" != "range 512 4095 range 512 4095 " ]; then
            rm -rf "$KIT"
            echo "build.sh g2: the built kernel does not have the storage window (blocks 512..4095)" >&2
            exit 1
        fi
        grep -q '^CONFIG_PR1SME_NAND_READONLY=y' "$KIT/linux.config" &&
            { rm -rf "$KIT"; echo "build.sh g2: the read-only patch is in the G2 kernel" >&2; exit 1; }
    elif [ "$TARGET" = g2-restore ]; then
        KIND="NAND restore kit (phase 3, writes block 3 only)"
        cp "$I/imx6ull-hp-prime-g2-restore.dtb" "$KIT/"
        cp "$ROOT/tools/g2/restore/ramboot.uu" "$KIT/ramboot.uu"
        cp "$(ls -d "$OUT"/build/busybox-*/ | head -1)/.config" "$KIT/busybox.config"
        cp "$WINDOW"/patches/0001-*.patch "$KIT/nand-write-window.patch"
        # The patch is in the kernel that was built: every window line in the built source tree.
        for f in drivers/mtd/mtdcore.c drivers/mtd/nand/raw/nand_base.c drivers/mtd/nand/raw/nand_bbt.c \
                 drivers/mtd/nand/raw/internals.h drivers/mtd/nand/raw/gpmi-nand/gpmi-nand.c \
                 include/linux/mtd/mtd.h include/linux/mtd/rawnand.h; do
            want=$(awk -v f="b/$f" '$0 == "+++ " f {on=1; next} /^\+\+\+ / {on=0} on && /^\+.*CONFIG_PR1SME_NAND_WRITE_WINDOW/ {n++} END {print n+0}' "$KIT/nand-write-window.patch")
            have=$(grep -c 'CONFIG_PR1SME_NAND_WRITE_WINDOW' "$LK/$f" || true)
            if [ "$want" = 0 ] || [ "$have" != "$want" ]; then
                rm -rf "$KIT"
                echo "build.sh g2-restore: $f in the built kernel has $have window lines, the patch $want" >&2
                exit 1
            fi
        done
        grep -q '^CONFIG_PR1SME_NAND_READONLY=y' "$KIT/linux.config" &&
            { rm -rf "$KIT"; echo "build.sh g2-restore: the read-only patch is in the restore kernel" >&2; exit 1; }
    elif [ "$TARGET" = g2-install ]; then
        KIND="NAND install kit (phase 4a, writes blocks 0..3 only)"
        cp "$I/imx6ull-hp-prime-g2-install.dtb" "$KIT/"
        cp "$ROOT/tools/g2/install/ramboot.uu" "$KIT/ramboot.uu"
        cp "$(ls -d "$OUT"/build/busybox-*/ | head -1)/.config" "$KIT/busybox.config"
        cp "$WINDOW"/patches/0001-*.patch "$KIT/nand-write-window.patch"
        cp "$WINDOW"/install/0001-*.patch "$KIT/nand-install-window.patch"
        # Both patches are in the kernel that was built: every window line of the first in the built
        # source tree, and the install window's bounds (Kconfig and static_assert) of the second.
        for f in drivers/mtd/mtdcore.c drivers/mtd/nand/raw/nand_base.c drivers/mtd/nand/raw/nand_bbt.c \
                 drivers/mtd/nand/raw/internals.h drivers/mtd/nand/raw/gpmi-nand/gpmi-nand.c \
                 include/linux/mtd/mtd.h include/linux/mtd/rawnand.h; do
            want=$(awk -v f="b/$f" '$0 == "+++ " f {on=1; next} /^\+\+\+ / {on=0} on && /^\+.*CONFIG_PR1SME_NAND_WRITE_WINDOW/ {n++} END {print n+0}' "$KIT/nand-write-window.patch")
            have=$(grep -c 'CONFIG_PR1SME_NAND_WRITE_WINDOW' "$LK/$f" || true)
            if [ "$want" = 0 ] || [ "$have" != "$want" ]; then
                rm -rf "$KIT"
                echo "build.sh g2-install: $f in the built kernel has $have window lines, the patch $want" >&2
                exit 1
            fi
        done
        if ! grep -q 'static_assert(CONFIG_PR1SME_NAND_WINDOW_FIRST == 0 &&' "$LK/include/linux/mtd/mtd.h" ||
           [ "$(awk '/^config PR1SME_NAND_WINDOW_(FIRST|LAST)$/{on=1} on && /range/{print; on=0}' "$LK/drivers/mtd/Kconfig" | tr -d '\t' | tr '\n' ' ')" != "range 0 3 range 0 3 " ]; then
            rm -rf "$KIT"
            echo "build.sh g2-install: the built kernel does not have the install window (blocks 0..3)" >&2
            exit 1
        fi
        grep -q '^CONFIG_PR1SME_NAND_READONLY=y' "$KIT/linux.config" &&
            { rm -rf "$KIT"; echo "build.sh g2-install: the read-only patch is in the install kernel" >&2; exit 1; }
    elif [ "$TARGET" = g2-hprestore ]; then
        KIND="HP restore kit (HP OS back from the backup, writes blocks 4..4095 only)"
        cp "$I/imx6ull-hp-prime-g2-hprestore.dtb" "$KIT/"
        cp "$ROOT/tools/g2/restore/ramboot-hp.uu" "$KIT/ramboot.uu"
        cp "$(ls -d "$OUT"/build/busybox-*/ | head -1)/.config" "$KIT/busybox.config"
        cp "$WINDOW"/patches/0001-*.patch "$KIT/nand-write-window.patch"
        cp "$WINDOW"/hprestore/0001-*.patch "$KIT/nand-hprestore-window.patch"
        for f in drivers/mtd/mtdcore.c drivers/mtd/nand/raw/nand_bbt.c \
                 drivers/mtd/nand/raw/internals.h drivers/mtd/nand/raw/gpmi-nand/gpmi-nand.c \
                 include/linux/mtd/mtd.h include/linux/mtd/rawnand.h; do
            want=$(awk -v f="b/$f" '$0 == "+++ " f {on=1; next} /^\+\+\+ / {on=0} on && /^\+.*CONFIG_PR1SME_NAND_WRITE_WINDOW/ {n++} END {print n+0}' "$KIT/nand-write-window.patch")
            have=$(grep -c 'CONFIG_PR1SME_NAND_WRITE_WINDOW' "$LK/$f" || true)
            if [ "$want" = 0 ] || [ "$have" != "$want" ]; then
                rm -rf "$KIT"
                echo "build.sh g2-hprestore: $f in the built kernel has $have window lines, the patch $want" >&2
                exit 1
            fi
        done
        # nand_base.c: the first patch's window lines, the second's (the bad-block table honoured) too.
        want=$(awk '$0 == "+++ b/drivers/mtd/nand/raw/nand_base.c" {on=1; next} /^\+\+\+ / {on=0} on && /^\+.*CONFIG_PR1SME_NAND_WRITE_WINDOW/ {n++} END {print n+0}' "$KIT/nand-write-window.patch")
        have=$(grep -c 'CONFIG_PR1SME_NAND_WRITE_WINDOW' "$LK/drivers/mtd/nand/raw/nand_base.c" || true)
        if [ "$have" != "$want" ] || ! grep -q 'PR1SME_NAND_WINDOW_FIRST >= 4) &&' "$LK/drivers/mtd/nand/raw/nand_base.c"; then
            rm -rf "$KIT"
            echo "build.sh g2-hprestore: nand_base.c in the built kernel is not the two patches'" >&2
            exit 1
        fi
        if ! grep -q 'static_assert(CONFIG_PR1SME_NAND_WINDOW_FIRST == 4 &&' "$LK/include/linux/mtd/mtd.h" ||
           [ "$(awk '/^config PR1SME_NAND_WINDOW_(FIRST|LAST)$/{on=1} on && /range/{print; on=0}' "$LK/drivers/mtd/Kconfig" | tr -d '\t' | tr '\n' ' ')" != "range 4 4095 range 4 4095 " ]; then
            rm -rf "$KIT"
            echo "build.sh g2-hprestore: the built kernel does not have the HP restore window (blocks 4..4095)" >&2
            exit 1
        fi
        grep -q '^CONFIG_PR1SME_NAND_READONLY=y' "$KIT/linux.config" &&
            { rm -rf "$KIT"; echo "build.sh g2-hprestore: the read-only patch is in the kernel" >&2; exit 1; }
    elif [ "$TARGET" = g2-osinstall ]; then
        KIND="Pr1sme install kit (Pr1sme alone in the NAND, writes blocks 12..4095 only)"
        cp "$I/imx6ull-hp-prime-g2-osinstall.dtb" "$KIT/"
        cp "$ROOT/tools/g2/osinstall/ramboot-os.uu" "$KIT/ramboot.uu"
        cp "$(ls -d "$OUT"/build/busybox-*/ | head -1)/.config" "$KIT/busybox.config"
        cp "$WINDOW"/patches/0001-*.patch "$KIT/nand-write-window.patch"
        cp "$WINDOW"/osinstall/0001-*.patch "$KIT/nand-osinstall-window.patch"
        for f in drivers/mtd/mtdcore.c drivers/mtd/nand/raw/nand_bbt.c \
                 drivers/mtd/nand/raw/internals.h drivers/mtd/nand/raw/gpmi-nand/gpmi-nand.c \
                 include/linux/mtd/mtd.h include/linux/mtd/rawnand.h; do
            want=$(awk -v f="b/$f" '$0 == "+++ " f {on=1; next} /^\+\+\+ / {on=0} on && /^\+.*CONFIG_PR1SME_NAND_WRITE_WINDOW/ {n++} END {print n+0}' "$KIT/nand-write-window.patch")
            have=$(grep -c 'CONFIG_PR1SME_NAND_WRITE_WINDOW' "$LK/$f" || true)
            if [ "$want" = 0 ] || [ "$have" != "$want" ]; then
                rm -rf "$KIT"
                echo "build.sh g2-osinstall: $f in the built kernel has $have window lines, the patch $want" >&2
                exit 1
            fi
        done
        # nand_base.c: the first patch's window lines, the second's (the bad-block table honoured) too.
        want=$(awk '$0 == "+++ b/drivers/mtd/nand/raw/nand_base.c" {on=1; next} /^\+\+\+ / {on=0} on && /^\+.*CONFIG_PR1SME_NAND_WRITE_WINDOW/ {n++} END {print n+0}' "$KIT/nand-write-window.patch")
        have=$(grep -c 'CONFIG_PR1SME_NAND_WRITE_WINDOW' "$LK/drivers/mtd/nand/raw/nand_base.c" || true)
        if [ "$have" != "$want" ] || ! grep -q 'PR1SME_NAND_WINDOW_FIRST >= 4) &&' "$LK/drivers/mtd/nand/raw/nand_base.c"; then
            rm -rf "$KIT"
            echo "build.sh g2-osinstall: nand_base.c in the built kernel is not the two patches'" >&2
            exit 1
        fi
        if ! grep -q 'static_assert(CONFIG_PR1SME_NAND_WINDOW_FIRST == 12 &&' "$LK/include/linux/mtd/mtd.h" ||
           [ "$(awk '/^config PR1SME_NAND_WINDOW_(FIRST|LAST)$/{on=1} on && /range/{print; on=0}' "$LK/drivers/mtd/Kconfig" | tr -d '\t' | tr '\n' ' ')" != "range 12 4095 range 12 4095 " ]; then
            rm -rf "$KIT"
            echo "build.sh g2-osinstall: the built kernel does not have the Pr1sme install window (blocks 12..4095)" >&2
            exit 1
        fi
        grep -q '^CONFIG_PR1SME_NAND_READONLY=y' "$KIT/linux.config" &&
            { rm -rf "$KIT"; echo "build.sh g2-osinstall: the read-only patch is in the kernel" >&2; exit 1; }
    else
        KIND="NAND backup kit (phase 1, read-only)"
        cp "$I/imx6ull-hp-prime-g2-backup.dtb" "$KIT/"
        cp "$ROOT/tools/g2/backup/ramboot.uu" "$KIT/ramboot.uu"
        cp "$(ls -d "$OUT"/build/busybox-*/ | head -1)/.config" "$KIT/busybox.config"
        cp "$HERE"/external/board/g2-backup/linux/patches/0001-*.patch "$KIT/nand-readonly.patch"
        # The patch is in the kernel that was built: every guard in the built source tree.
        for f in drivers/mtd/mtdcore.c drivers/mtd/nand/raw/nand_base.c drivers/mtd/nand/raw/nand_bbt.c \
                 drivers/mtd/nand/raw/internals.h drivers/mtd/nand/raw/gpmi-nand/gpmi-nand.c; do
            want=$(awk -v f="b/$f" '$0 == "+++ " f {on=1; next} /^\+\+\+ / {on=0} on && /^\+.*CONFIG_PR1SME_NAND_READONLY/ {n++} END {print n+0}' "$KIT/nand-readonly.patch")
            have=$(grep -c 'CONFIG_PR1SME_NAND_READONLY' "$LK/$f" || true)
            if [ "$want" = 0 ] || [ "$have" != "$want" ]; then
                rm -rf "$KIT"
                echo "build.sh g2-backup: $f in the built kernel has $have read-only guards, the patch $want" >&2
                exit 1
            fi
        done
    fi
    {
        echo "Pr1sme G2 $KIND, built $(date -u +%Y-%m-%dT%H:%MZ)"
        echo "source: $(cd "$ROOT" && git describe --always --dirty 2>/dev/null || echo unknown)"
        [ -z "$DISPLAY_CONF" ] || echo "display values:" $(grep -v '^[[:space:]]*#' "$DISPLAY_CONF")
        echo "U-Boot: $(basename "$UB")  Linux: $(basename "$LK")  Buildroot: $BR_VERSION"
    } > "$KIT/KIT-INFO"
    (cd "$KIT" && sha256sum -- * > SHA256SUMS)
    echo "== safety check of the kit (tools/g2/check.sh)"
    if ! "$ROOT/tools/g2/check.sh" "$KIT"; then
        rm -rf "$KIT"
        echo "build.sh $TARGET: the kit FAILED its safety check and was deleted." >&2
        exit 1
    fi
fi

# 7. Report.
echo
echo "Pr1sme image ($TARGET) in $I, built in $(( ($(date +%s) - start) / 60 )) min:"
case $TARGET in
    qemu|qemu-nandtest) FILES="zImage imx6ul-14x14-evk.dtb rootfs.cpio.gz" ;;
    g2) FILES="u-boot-dtb.imx zImage imx6ull-hp-prime-g2.dtb imx6ull-hp-prime-g2-nand.dtb rootfs.cpio.uboot" ;;
    g2-backup) FILES="u-boot-dtb.imx zImage imx6ull-hp-prime-g2-backup.dtb rootfs.cpio.uboot" ;;
    g2-restore) FILES="u-boot-dtb.imx zImage imx6ull-hp-prime-g2-restore.dtb rootfs.cpio.uboot" ;;
    g2-install) FILES="u-boot-dtb.imx zImage imx6ull-hp-prime-g2-install.dtb rootfs.cpio.uboot" ;;
    g2-hprestore) FILES="u-boot-dtb.imx zImage imx6ull-hp-prime-g2-hprestore.dtb rootfs.cpio.uboot" ;;
    g2-osinstall) FILES="u-boot-dtb.imx zImage imx6ull-hp-prime-g2-osinstall.dtb rootfs.cpio.uboot" ;;
    qemu-nandrestore|qemu-nandinstall|qemu-nandhprestore|qemu-nandosinstall|qemu-nandstorage) FILES="zImage imx6ul-14x14-evk.dtb rootfs.cpio.gz" ;;
esac
for f in $FILES; do
    printf '  %-24s %8s KiB\n' "$f" $(( $(stat -c %s "$I/$f") / 1024 ))
done
for b in "$I"/apps/*.p1app; do
    if [ -d "$b" ]; then
        printf '  %-24s %8s KiB\n' "apps/$(basename "$b")" "$(du -sk --apparent-size "$b" | cut -f1)"
    fi
done
printf '  %-24s %8s KiB\n' "(rootfs unpacked)" "$(du -sk --apparent-size "$OUT/target" | cut -f1)"
[ ! -f "$OUT/target/usr/bin/pr1sme" ] ||
    printf '  %-24s %8s KiB\n' "(/usr/bin/pr1sme)" $(( $(stat -c %s "$OUT/target/usr/bin/pr1sme") / 1024 ))
if [ "$TARGET" = g2-backup ]; then
    echo "The NAND backup kit (read-only), checked: $OUT/kit. A human step (reads the NAND, writes"
    echo "nothing): docs/GUIDE.md, \"Backing up the calculator's storage\", then tools/g2/backup/backup.sh."
elif [ "$TARGET" = g2-restore ]; then
    echo "The NAND restore kit (writes block 3 only), checked: $OUT/kit. A human step (the first NAND"
    echo "write): docs/GUIDE.md, \"Phase 3: proving a restore (block 3 only)\", then tools/g2/restore/restore.sh."
elif [ "$TARGET" = g2-install ]; then
    echo "The NAND install kit (writes blocks 0..3 only), checked: $OUT/kit. A human step: docs/GUIDE.md,"
    echo "\"Phase 4a: installing the loader\", then tools/g2/install/install.sh (uninstall.sh to undo)."
elif [ "$TARGET" = g2-hprestore ]; then
    echo "The HP restore kit (writes blocks 4..4095 only), checked: $OUT/kit. A human step: docs/GUIDE.md,"
    echo "\"Back to HP OS\", then tools/g2/restore/restore-hp.sh (prove first)."
elif [ "$TARGET" = g2-osinstall ]; then
    echo "The Pr1sme install kit (writes blocks 12..4095 only), checked: $OUT/kit. A human step: docs/GUIDE.md,"
    echo "\"Pr1sme alone in the NAND\", then tools/g2/osinstall/install-pr1sme.sh."
elif [ "$TARGET" = qemu-nandosinstall ]; then
    echo "The Pr1sme install test image: tools/g2/osinstall/tests/qemu-osinstall-test.sh"
elif [ "$TARGET" = qemu-nandstorage ]; then
    echo "The storage test image: tools/g2/storage/tests/qemu-storage-test.sh"
elif [ "$TARGET" = qemu-nandhprestore ]; then
    echo "The HP restore test image: tools/g2/restore/tests/qemu-hprestore-test.sh"
elif [ "$TARGET" = qemu-nandinstall ]; then
    echo "The NAND install test image: tools/g2/install/tests/qemu-install-test.sh"
elif [ "$TARGET" = qemu-nandrestore ]; then
    echo "The NAND restore test image: tools/g2/restore/tests/qemu-restore-test.sh"
elif [ "$TARGET" = qemu-nandtest ]; then
    echo "The NAND test image: tools/g2/backup/tests/qemu-readonly-test.sh"
elif [ "$TARGET" = g2 ]; then
    echo "The RAM-boot kit, checked: $OUT/kit. First test on a G2 (a human step, nothing written to"
    echo "the calculator): docs/GUIDE.md, then tools/g2/ramboot/ramboot.sh."
else
    echo "Run it: tools/image/run-qemu.sh   (smoke test: tools/image/run-qemu.sh --smoke)"
fi
