#!/usr/bin/env bash
# Build the Pr1sme Linux image: kernel (zImage), device tree, and an initramfs root
# filesystem with BusyBox, MicroPython and /usr/bin/pr1sme. Everything happens in
# ~/.cache/prisme (PRISME_CACHE): no sudo, nothing installed on the system.
#
#   tools/image/build.sh            # = qemu: QEMU mcimx6ul-evk (i.MX6UL), see run-qemu.sh
#   tools/image/build.sh g2         # HP Prime G2, milestone 1: the RAM-boot kit (tools/g2/ramboot),
#                                   # checked by tools/g2/check.sh, deleted if a check fails
#   tools/image/build.sh qemu source  # only download every source and check its hash
#
# Environment:
#   PRISME_BIN=path     use this ARM binary as /usr/bin/pr1sme instead of building prisme-device
#   PRISME_NO_GIAC=1    build pr1sme without Giac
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
    *) echo "usage: $0 [qemu|g2]" >&2; exit 2 ;;
esac
OUT=$IMG/out-$TARGET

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
MPY=$CACHE/micropython/ports/unix/build-arm/micropython
echo "== MicroPython for ARM (tools/micropython/build.sh --arm)"
"$ROOT/tools/micropython/build.sh" --arm

# Buildroot.
(cd "$DL" && fetch "$BR_URL" "buildroot-$BR_VERSION.tar.xz" "$BR_SHA")
[ -d "$BR" ] || tar xJf "$DL/buildroot-$BR_VERSION.tar.xz" -C "$IMG"

# G2: the display values to build in (pr1sme-display --save), checked here: only the known
# settings, whole numbers (gamma: 8 of them). pr1sme-display checks the ranges again at boot.
DISPLAY_CONF=
if [ "$TARGET" = g2 ]; then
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

# Buildroot, with a clean environment (it refuses some variables, and its PATH must be sane).
BIN=
br() {
    env -i HOME="$HOME" TERM="${TERM:-dumb}" LANG=C.UTF-8 \
        PATH="$HOSTTOOLS/bin:/usr/local/bin:/usr/bin:/bin" \
        PRISME_TC="$TC" PRISME_BIN="$BIN" PRISME_MICROPYTHON="$MPY" PRISME_G2_DISPLAY="$DISPLAY_CONF" BR2_DL_DIR="$DL" \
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
if [ -n "${PRISME_BIN:-}" ]; then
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
file "$SRC_BIN" | grep -q 'ARM' || { echo "$SRC_BIN is not an ARM binary" >&2; exit 1; }
BIN=$OUT/pr1sme-bin/pr1sme
"$TC/bin/arm-buildroot-linux-musleabihf-strip" -o "$BIN" "$SRC_BIN"

# 5. Buildroot. Buildroot does not notice a changed kernel fragment or patch by itself: rebuild
#    the kernel when they differ from the ones last built (both images take the G2's patches).
echo "== Buildroot $BR_VERSION: $DEFCONFIG"
br "$DEFCONFIG" > /dev/null
FRAGMENT=$OUT/linux.fragment.current
cat "$HERE/external/board/common/linux.fragment" "$HERE"/external/board/common/linux/patches/*.patch \
    "$HERE"/external/board/g2/linux/patches/*.patch > "$FRAGMENT"
if [ "$TARGET" = g2 ]; then
    cat "$HERE/external/board/g2/linux/linux.fragment" \
        "$HERE/external/board/g2/linux/imx6ull-hp-prime-g2.dts" >> "$FRAGMENT"
fi
if [ -d "$OUT/build" ] && ! cmp -s "$FRAGMENT" "$OUT/linux.fragment.built"; then
    echo "== kernel fragment changed: rebuilding the kernel"
    br linux-dirclean
fi
if [ "$TARGET" = g2 ] && [ -d "$OUT/build" ] &&
   ! cat "$HERE"/external/board/g2/uboot/*.patch | cmp -s - "$OUT/uboot.patches.built"; then
    echo "== U-Boot patches changed: rebuilding U-Boot"
    br uboot-dirclean
fi
br
cp "$FRAGMENT" "$OUT/linux.fragment.built"
[ "$TARGET" != g2 ] || cat "$HERE"/external/board/g2/uboot/*.patch > "$OUT/uboot.patches.built"

# 6. G2: assemble the RAM-boot kit and check it; a kit that fails a check is deleted.
I=$OUT/images
if [ "$TARGET" = g2 ]; then
    KIT=$OUT/kit
    rm -rf "$KIT"
    mkdir -p "$KIT"
    UB=$(ls -d "$OUT"/build/uboot-*/ | head -1)
    LK=$(ls -d "$OUT"/build/linux-[0-9]*/ | head -1)
    cp "$I/u-boot-dtb.imx" "$I/zImage" "$I/imx6ull-hp-prime-g2.dtb" "$I/rootfs.cpio.uboot" "$KIT/"
    cp "$UB/u-boot.dtb" "$KIT/u-boot.dtb"
    cp "$UB/.config" "$KIT/u-boot.config"
    cp "$LK/.config" "$KIT/linux.config"
    cp "$ROOT/tools/g2/ramboot/ramboot.uu" "$KIT/"
    {
        echo "Pr1sme G2 RAM-boot kit (milestone 1), built $(date -u +%Y-%m-%dT%H:%MZ)"
        echo "source: $(cd "$ROOT" && git describe --always --dirty 2>/dev/null || echo unknown)"
        [ -z "$DISPLAY_CONF" ] || echo "display values:" $(grep -v '^[[:space:]]*#' "$DISPLAY_CONF")
        echo "U-Boot: $(basename "$UB")  Linux: $(basename "$LK")  Buildroot: $BR_VERSION"
    } > "$KIT/KIT-INFO"
    (cd "$KIT" && sha256sum -- * > SHA256SUMS)
    echo "== safety check of the kit (tools/g2/check.sh)"
    if ! "$ROOT/tools/g2/check.sh" "$KIT"; then
        rm -rf "$KIT"
        echo "build.sh g2: the kit FAILED its safety check and was deleted." >&2
        exit 1
    fi
fi

# 7. Report.
echo
echo "Pr1sme image ($TARGET) in $I, built in $(( ($(date +%s) - start) / 60 )) min:"
case $TARGET in
    qemu) FILES="zImage imx6ul-14x14-evk.dtb rootfs.cpio.gz" ;;
    g2) FILES="u-boot-dtb.imx zImage imx6ull-hp-prime-g2.dtb rootfs.cpio.uboot" ;;
esac
for f in $FILES; do
    printf '  %-24s %8s KiB\n' "$f" $(( $(stat -c %s "$I/$f") / 1024 ))
done
printf '  %-24s %8s KiB\n' "(rootfs unpacked)" "$(du -sk --apparent-size "$OUT/target" | cut -f1)"
printf '  %-24s %8s KiB\n' "(/usr/bin/pr1sme)" $(( $(stat -c %s "$OUT/target/usr/bin/pr1sme") / 1024 ))
if [ "$TARGET" = g2 ]; then
    echo "The RAM-boot kit, checked: $OUT/kit. First test on a G2 (a human step, nothing written to"
    echo "the calculator): docs/GUIDE.md, then tools/g2/ramboot/ramboot.sh."
else
    echo "Run it: tools/image/run-qemu.sh   (smoke test: tools/image/run-qemu.sh --smoke)"
fi
